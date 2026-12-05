use std::collections::BTreeMap;

use agentic_core::{DomObservation, web_form::WebField, workflow::Workflow};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::{
    LlmPlanner, Plan, PlanRequest, PlanResponse, PlannerError, TokenUsage, client, endpoint,
    planning_input, validate_model, web_form_schema,
};

pub const DEFAULT_LOCAL_BASE_URL: &str = "http://127.0.0.1:8080/v1";
pub const DEFAULT_LOCAL_MODEL: &str = "qwen3-4b-instruct-2507";

pub struct LocalPlanner {
    client: Client,
    endpoint: Url,
    model: String,
}

impl LocalPlanner {
    pub fn new(base_url: &str, model: String) -> Result<Self, PlannerError> {
        validate_model(&model)?;
        let endpoint = endpoint(base_url, "chat/completions", true)?;
        Ok(Self {
            client: client(&endpoint)?,
            endpoint,
            model,
        })
    }

    pub fn prepare(
        &self,
        prompt: &str,
        observation: &DomObservation,
    ) -> Result<PlanRequest, PlannerError> {
        let input = planning_input(prompt, observation)?;
        let schema = json!({
            "type": "object",
            "properties": {
                "status": { "type": "string", "enum": ["ready", "unsupported"] },
                "requester": { "type": "string" },
                "message": { "type": "string" }
            },
            "required": ["status", "requester", "message"],
            "additionalProperties": false
        });
        self.request(include_str!("local_instructions.txt"), input, schema, parse)
    }

    pub fn prepare_web(
        &self,
        prompt: &str,
        fields: &[WebField],
    ) -> Result<PlanRequest<BTreeMap<String, String>>, PlannerError> {
        let (input, schema) = web_form_schema(prompt, fields)?;
        self.request(
            include_str!("web_instructions.txt"),
            input,
            schema,
            parse_web,
        )
    }

    fn request<T>(
        &self,
        instructions: &str,
        input: Value,
        schema: Value,
        parse: fn(Value) -> Result<PlanResponse<T>, PlannerError>,
    ) -> Result<PlanRequest<T>, PlannerError> {
        let body = json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": instructions },
                { "role": "user", "content": input.to_string() }
            ],
            "temperature": 0,
            "max_tokens": 1024,
            "response_format": {
                "type": "json_schema",
                "schema": schema
            },
            "chat_template_kwargs": { "enable_thinking": false }
        });
        let request = self
            .client
            .post(self.endpoint.clone())
            .json(&body)
            .build()
            .map_err(|_| PlannerError::RequestSetup)?;
        Ok(PlanRequest {
            client: self.client.clone(),
            request,
            parse,
        })
    }
}

impl LlmPlanner for LocalPlanner {
    fn prepare_service_request(
        &self,
        prompt: &str,
        observation: &DomObservation,
    ) -> Result<PlanRequest<Plan>, PlannerError> {
        self.prepare(prompt, observation)
    }

    fn prepare_web_form(
        &self,
        prompt: &str,
        fields: &[WebField],
    ) -> Result<PlanRequest<BTreeMap<String, String>>, PlannerError> {
        self.prepare_web(prompt, fields)
    }
}

fn structured_content<T: serde::de::DeserializeOwned>(
    body: Value,
) -> Result<(T, TokenUsage), PlannerError> {
    let response: ChatResponse =
        serde_json::from_value(body).map_err(|_| PlannerError::InvalidResponse)?;
    let usage = response
        .usage
        .map(|usage| TokenUsage {
            input_tokens: usage.prompt_tokens,
            output_tokens: usage.completion_tokens,
        })
        .unwrap_or_default();
    let [choice] = response.choices.as_slice() else {
        return Err(PlannerError::InvalidResponse);
    };
    if choice.finish_reason.as_deref() != Some("stop") {
        return Err(PlannerError::Incomplete);
    }
    if choice.message.refusal.is_some() {
        return Err(PlannerError::Refused);
    }
    let content = choice
        .message
        .content
        .as_deref()
        .ok_or(PlannerError::InvalidResponse)?;
    let parsed = serde_json::from_str(content).map_err(|_| PlannerError::InvalidResponse)?;
    Ok((parsed, usage))
}

fn parse(body: Value) -> Result<PlanResponse<Plan>, PlannerError> {
    let (form, usage): (ParsedRequest, TokenUsage) = structured_content(body)?;
    if matches!(form.status, Status::Unsupported)
        || form.requester.trim().is_empty()
        || form.message.trim().is_empty()
    {
        return Err(PlannerError::Unsupported);
    }
    Ok(PlanResponse {
        data: Plan {
            workflow: Workflow::service_request(),
            values: BTreeMap::from([
                ("requester".to_owned(), form.requester),
                ("message".to_owned(), form.message),
            ]),
        },
        usage,
    })
}

fn parse_web(body: Value) -> Result<PlanResponse<BTreeMap<String, String>>, PlannerError> {
    let (form, usage): (ParsedWeb, TokenUsage) = structured_content(body)?;
    if matches!(form.status, Status::Unsupported) {
        return Err(PlannerError::Unsupported);
    }
    Ok(PlanResponse {
        data: form.values,
        usage,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedWeb {
    status: Status,
    values: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
    #[serde(default)]
    usage: Option<ChatUsage>,
}

#[derive(Deserialize)]
struct ChatUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
}

#[derive(Deserialize)]
struct ChatChoice {
    finish_reason: Option<String>,
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: Option<String>,
    refusal: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedRequest {
    status: Status,
    requester: String,
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ready,
    Unsupported,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_provider_rejects_non_loopback_endpoint() {
        assert!(matches!(
            LocalPlanner::new("https://example.com/v1", DEFAULT_LOCAL_MODEL.to_owned()),
            Err(PlannerError::InvalidLocalUrl)
        ));
    }

    #[test]
    fn local_parser_extracts_token_usage_for_service_and_web_responses() {
        let body = json!({
            "choices": [{
                "finish_reason": "stop",
                "message": {
                    "content": "{\"status\":\"ready\",\"values\":{\"email\":\"a@example.com\"}}"
                }
            }],
            "usage": {
                "prompt_tokens": 120,
                "completion_tokens": 28
            }
        });
        let parsed = parse_web(body).unwrap();
        assert_eq!(
            parsed.data.get("email").map(String::as_str),
            Some("a@example.com")
        );
        assert_eq!(
            parsed.usage,
            TokenUsage {
                input_tokens: 120,
                output_tokens: 28,
            }
        );
    }
}
