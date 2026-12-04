use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    schema_version: u32,
    workflow_id: String,
    workflow_version: u32,
    #[serde(rename = "fixture")]
    _fixture: Fixture,
    parameters: BTreeMap<String, ParameterKind>,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Fixture {
    ServiceRequest,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ParameterKind {
    String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Name,
    Description,
}

impl Field {
    pub fn id(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Description => "description",
        }
    }

    fn valid(self, value: &str) -> bool {
        let limit = match self {
            Self::Name => 100,
            Self::Description => 4_000,
        };
        !value.trim().is_empty()
            && value.chars().count() <= limit
            && value.chars().all(|ch| {
                !ch.is_control() || (self == Self::Description && matches!(ch, '\n' | '\t'))
            })
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Navigate {},
    Fill { field: Field, parameter: String },
    Submit {},
    WaitForReceipt {},
}

#[derive(Debug)]
pub struct BoundWorkflow {
    pub(crate) id: String,
    pub(crate) version: u32,
    pub(crate) fields: [(Field, String); 2],
}

#[derive(Debug, Error)]
pub enum WorkflowError {
    #[error("unsupported workflow schema version {0}")]
    Version(u32),
    #[error("workflow ID or version is invalid")]
    Identity,
    #[error("expected navigate, two distinct field fills, submit and wait_for_receipt")]
    Steps,
    #[error("parameter declarations and values must match the two fill steps")]
    Parameters,
    #[error("invalid value for field {0}")]
    InvalidValue(&'static str),
}

impl Workflow {
    pub fn service_request() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            workflow_id: "service-request".to_owned(),
            workflow_version: 1,
            _fixture: Fixture::ServiceRequest,
            parameters: BTreeMap::from([
                ("requester".to_owned(), ParameterKind::String),
                ("message".to_owned(), ParameterKind::String),
            ]),
            steps: vec![
                Step::Navigate {},
                Step::Fill {
                    field: Field::Name,
                    parameter: "requester".to_owned(),
                },
                Step::Fill {
                    field: Field::Description,
                    parameter: "message".to_owned(),
                },
                Step::Submit {},
                Step::WaitForReceipt {},
            ],
        }
    }

    pub fn bind(
        &self,
        mut values: BTreeMap<String, String>,
    ) -> Result<BoundWorkflow, WorkflowError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(WorkflowError::Version(self.schema_version));
        }
        if !valid_identifier(&self.workflow_id) || self.workflow_version == 0 {
            return Err(WorkflowError::Identity);
        }

        let [
            Step::Navigate {},
            Step::Fill {
                field: first,
                parameter: first_parameter,
            },
            Step::Fill {
                field: second,
                parameter: second_parameter,
            },
            Step::Submit {},
            Step::WaitForReceipt {},
        ] = self.steps.as_slice()
        else {
            return Err(WorkflowError::Steps);
        };
        if first == second {
            return Err(WorkflowError::Steps);
        }
        if self.parameters.len() != 2 || values.len() != 2 || first_parameter == second_parameter {
            return Err(WorkflowError::Parameters);
        }
        let mut bind = |field: Field, parameter: &str| {
            if !valid_identifier(parameter) || !self.parameters.contains_key(parameter) {
                return Err(WorkflowError::Parameters);
            }
            let value = values.remove(parameter).ok_or(WorkflowError::Parameters)?;
            let value = value.replace("\r\n", "\n").replace('\r', "\n");
            if !field.valid(&value) {
                return Err(WorkflowError::InvalidValue(field.id()));
            }
            Ok((field, value))
        };

        Ok(BoundWorkflow {
            id: self.workflow_id.clone(),
            version: self.workflow_version,
            fields: [
                bind(*first, first_parameter)?,
                bind(*second, second_parameter)?,
            ],
        })
    }
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}
