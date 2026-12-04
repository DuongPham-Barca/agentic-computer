use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::replay::ReplayInput;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WebField {
    pub name: String,
    pub label: String,
    pub kind: String,
    pub required: bool,
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WebWorkflow {
    pub schema_version: u32,
    pub url: String,
    pub action: String,
    pub success_text: String,
    pub fields: Vec<WebField>,
}

impl WebWorkflow {
    pub fn bind<'a>(
        &'a self,
        values: &'a BTreeMap<String, String>,
    ) -> Result<ReplayInput<'a>, &'static str> {
        if self.schema_version != 2
            || self.fields.is_empty()
            || self.fields.len() > 12
            || self
                .fields
                .windows(2)
                .any(|pair| pair[0].name >= pair[1].name)
        {
            return Err("Workflow của form web không hợp lệ.");
        }
        if self.fields.len() != values.len() {
            return Err("Dữ liệu replay phải khớp với các trường của workflow.");
        }
        let mut fields = Vec::with_capacity(values.len());
        for field in &self.fields {
            let value = values
                .get(&field.name)
                .ok_or("Thiếu trường trong dữ liệu.")?;
            if (field.required && value.trim().is_empty())
                || value.chars().count() > 4_000
                || value
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
            {
                return Err("Giá trị trường bị thiếu hoặc không hợp lệ.");
            }
            fields.push((field.name.as_str(), value.as_str()));
        }
        Ok(ReplayInput {
            id: "web-form",
            version: 1,
            fields,
        })
    }
}
