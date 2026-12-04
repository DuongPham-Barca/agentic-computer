use agentic_core::DomObservation;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::{Plan, PlanRequest, PlannerError, client, endpoint, planning_input, validate_model};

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
        let body = json!({
            "model": self.model,
            "instructions": include_str!("instructions.txt"),
            "input": input.to_string(),
            "max_output_tokens": 2000,
            "store": false,
            "text": {
                "format": { "type": "json_schema", "name": "service_request_plan_v1", "strict": true, "schema": schema }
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

fn parse(body: Value) -> Result<Plan, PlannerError> {
    let response: ResponsesBody =
        serde_json::from_value(body).map_err(|_| PlannerError::InvalidResponse)?;
    if response.status != "completed" {
        return Err(PlannerError::Incomplete);
    }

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
    let reply: Reply = serde_json::from_str(text).map_err(|_| PlannerError::InvalidResponse)?;
    match reply.result {
        PlanResult::Ready { plan } => Ok(plan),
        PlanResult::Unsupported {} => Err(PlannerError::Unsupported),
    }
}

#[derive(Deserialize)]
struct ResponsesBody {
    status: String,
    output: Vec<OutputItem>,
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
