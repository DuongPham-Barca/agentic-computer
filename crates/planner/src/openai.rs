use std::collections::BTreeMap;

use agentic_core::{DomObservation, web_form::WebField};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::{
    LlmPlanner, Plan, PlanRequest, PlanResponse, PlannerError, TokenUsage, client, endpoint,
    planning_input, validate_model, web_form_schema,
};

pub const DEFAULT_MODEL: &str = "gpt-4.1-mini";
pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

pub struct OpenAiPlanner {
    client: Client,
    endpoint: Url,
    model: String,
    api_key: String,
}

impl OpenAiPlanner {
    pub fn new(api_key: String, base_url: &str, model: String) -> Result<Self, PlannerError> {
        if api_key.trim().is_empty() {
            return Err(PlannerError::MissingApiKey);
        }
        validate_model(&model)?;
        let endpoint = endpoint(base_url, "responses", false)?;
        Ok(Self {
            client: client(&endpoint)?,
            endpoint,
            model,
            api_key,
        })
    }

    pub fn prepare(
        &self,
        prompt: &str,
        observation: &DomObservation,
    ) -> Result<PlanRequest, PlannerError> {
        let input = planning_input(prompt, observation)?;
        let schema: Value = serde_json::from_str(include_str!("plan_schema.json"))
            .map_err(|_| PlannerError::RequestSetup)?;
        self.build_request(
            include_str!("instructions.txt"),
            input,
            "service_request_plan_v1",
            schema,
            parse,
        )
    }

    pub fn prepare_web(
        &self,
        prompt: &str,
        fields: &[WebField],
    ) -> Result<PlanRequest<BTreeMap<String, String>>, PlannerError> {
        let (input, schema) = web_form_schema(prompt, fields)?;
        self.build_request(
            include_str!("web_instructions.txt"),
            input,
            "web_form_values_v2",
            schema,
            parse_web,
        )
    }

    fn build_request<T>(
        &self,
        instructions: &str,
        input: Value,
        schema_name: &str,
        schema: Value,
        parse: fn(Value) -> Result<PlanResponse<T>, PlannerError>,
    ) -> Result<PlanRequest<T>, PlannerError> {
        let body = json!({
            "model": self.model,
            "instructions": instructions,
            "input": input.to_string(),
            "max_output_tokens": 2000,
            "store": false,
            "text": {
                "format": { "type": "json_schema", "name": schema_name, "strict": true, "schema": schema }
            }
        });
        let request = self
            .client
            .post(self.endpoint.clone())
            .bearer_auth(&self.api_key)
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

impl LlmPlanner for OpenAiPlanner {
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

fn extract_output_text(body: Value) -> Result<(String, TokenUsage), PlannerError> {
    let response: ResponsesBody =
        serde_json::from_value(body).map_err(|_| PlannerError::InvalidResponse)?;
    if response.status != "completed" {
        return Err(PlannerError::Incomplete);
    }
    let usage = response
        .usage
        .map(|usage| TokenUsage {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
        })
        .unwrap_or_default();

    let mut texts = Vec::new();
    for item in response.output {
        if let OutputItem::Message { role, content } = item
            && role == "assistant"
        {
            for item in content {
                match item {
                    MessageContent::OutputText { text } => texts.push(text),
                    MessageContent::Refusal => return Err(PlannerError::Refused),
                    MessageContent::Other => {}
                }
            }
        }
    }
    let [text] = texts.as_slice() else {
        return Err(PlannerError::InvalidResponse);
    };
    Ok((text.clone(), usage))
}

fn parse(body: Value) -> Result<PlanResponse<Plan>, PlannerError> {
    let (text, usage) = extract_output_text(body)?;
    let reply: Reply = serde_json::from_str(&text).map_err(|_| PlannerError::InvalidResponse)?;
    match reply.result {
        PlanResult::Ready { plan } => Ok(PlanResponse { data: plan, usage }),
        PlanResult::Unsupported {} => Err(PlannerError::Unsupported),
    }
}

fn parse_web(body: Value) -> Result<PlanResponse<BTreeMap<String, String>>, PlannerError> {
    let (text, usage) = extract_output_text(body)?;
    let reply: ParsedWeb =
        serde_json::from_str(&text).map_err(|_| PlannerError::InvalidResponse)?;
    match reply.status {
        WebStatus::Ready => Ok(PlanResponse {
            data: reply.values,
            usage,
        }),
        WebStatus::Unsupported => Err(PlannerError::Unsupported),
    }
}

#[derive(Deserialize)]
struct ResponsesBody {
    status: String,
    output: Vec<OutputItem>,
    #[serde(default)]
    usage: Option<ResponsesUsage>,
}

#[derive(Deserialize)]
struct ResponsesUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OutputItem {
    Message {
        role: String,
        content: Vec<MessageContent>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum MessageContent {
    OutputText {
        text: String,
    },
    Refusal,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    result: PlanResult,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum PlanResult {
    Ready { plan: Plan },
    Unsupported {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedWeb {
    status: WebStatus,
    values: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum WebStatus {
    Ready,
    Unsupported,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_web_parser_extracts_values_and_token_usage() {
        let body = json!({
            "status": "completed",
            "output": [{
                "type": "message",
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": "{\"status\":\"ready\",\"values\":{\"full_name\":\"Nguyễn An\",\"email\":\"an@example.com\"}}"
                }]
            }],
            "usage": {
                "input_tokens": 240,
                "output_tokens": 41
            }
        });
        let parsed = parse_web(body).unwrap();
        assert_eq!(
            parsed.data.get("full_name").map(String::as_str),
            Some("Nguyễn An")
        );
        assert_eq!(
            parsed.usage,
            TokenUsage {
                input_tokens: 240,
                output_tokens: 41,
            }
        );
    }

    #[test]
    fn openai_web_parser_handles_unsupported_and_refusal() {
        let unsupported = json!({
            "status": "completed",
            "output": [{
                "type": "message",
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": "{\"status\":\"unsupported\",\"values\":{}}"
                }]
            }]
        });
        assert!(matches!(
            parse_web(unsupported),
            Err(PlannerError::Unsupported)
        ));

        let refusal = json!({
            "status": "completed",
            "output": [{
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "refusal" }]
            }]
        });
        assert!(matches!(parse_web(refusal), Err(PlannerError::Refused)));
    }
}
