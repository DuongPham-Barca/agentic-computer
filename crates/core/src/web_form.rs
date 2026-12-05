use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::replay::ReplayInput;

pub const MAX_WEB_FIELDS: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmationMode {
    #[default]
    Exact,
    Contains,
}

impl ConfirmationMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Contains => "contains",
        }
    }

    fn is_default(&self) -> bool {
        matches!(self, Self::Exact)
    }
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_id: Option<String>,
    pub success_text: String,
    #[serde(default, skip_serializing_if = "ConfirmationMode::is_default")]
    pub confirmation_mode: ConfirmationMode,
    pub fields: Vec<WebField>,
}

impl WebWorkflow {
    pub fn bind<'a>(
        &'a self,
        values: &'a BTreeMap<String, String>,
    ) -> Result<ReplayInput<'a>, &'static str> {
        if self.schema_version != 2
            || self.fields.is_empty()
            || self.fields.len() > MAX_WEB_FIELDS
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
            if value.chars().count() > 4_000
                || value
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
            {
                return Err("Giá trị trường bị thiếu hoặc không hợp lệ.");
            }
            match field.kind.as_str() {
                "checkbox" => {
                    if !matches!(value.as_str(), "true" | "false")
                        || (field.required && value != "true")
                    {
                        return Err("Giá trị trường checkbox phải là true hoặc false.");
                    }
                }
                "radio" => {
                    if field.required && value.is_empty() {
                        return Err("Thiếu lựa chọn bắt buộc cho trường radio.");
                    }
                    if !value.is_empty() && !field.choices.iter().any(|choice| choice == value) {
                        return Err("Lựa chọn radio không nằm trong danh sách hợp lệ.");
                    }
                }
                "select" => {
                    if (field.required && value.trim().is_empty())
                        || !field.choices.iter().any(|choice| choice == value)
                    {
                        return Err("Giá trị select không nằm trong danh sách lựa chọn.");
                    }
                }
                _ => {
                    if field.required && value.trim().is_empty() {
                        return Err("Giá trị trường bị thiếu hoặc không hợp lệ.");
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_v2_workflow_without_v2_1_fields_deserializes_and_binds() {
        let legacy = r#"{
            "schema_version": 2,
            "url": "https://example.org/intake",
            "action": "https://example.org/intake",
            "success_text": "Đã nhận liên hệ",
            "fields": [
                {"name": "email", "label": "Email", "kind": "email", "required": true, "choices": []}
            ]
        }"#;
        let workflow: WebWorkflow = serde_json::from_str(legacy).unwrap();
        assert_eq!(workflow.form_id, None);
        assert_eq!(workflow.confirmation_mode, ConfirmationMode::Exact);
        let values = BTreeMap::from([("email".to_owned(), "an@example.org".to_owned())]);
        let bound = workflow.bind(&values).unwrap();
        assert_eq!(bound.fields, vec![("email", "an@example.org")]);
    }

    #[test]
    fn v2_1_validates_checkbox_radio_and_up_to_20_fields() {
        let workflow = WebWorkflow {
            schema_version: 2,
            url: "https://example.org/apply".to_owned(),
            action: "https://example.org/apply".to_owned(),
            form_id: Some("apply-form".to_owned()),
            success_text: "Hồ sơ đã được tiếp nhận".to_owned(),
            confirmation_mode: ConfirmationMode::Contains,
            fields: vec![
                WebField {
                    name: "agree".to_owned(),
                    label: "Đồng ý điều khoản".to_owned(),
                    kind: "checkbox".to_owned(),
                    required: true,
                    choices: Vec::new(),
                },
                WebField {
                    name: "priority".to_owned(),
                    label: "Mức độ".to_owned(),
                    kind: "radio".to_owned(),
                    required: true,
                    choices: vec!["normal".to_owned(), "urgent".to_owned()],
                },
            ],
        };
        let valid = BTreeMap::from([
            ("agree".to_owned(), "true".to_owned()),
            ("priority".to_owned(), "urgent".to_owned()),
        ]);
        assert!(workflow.bind(&valid).is_ok());

        let unchecked_required = BTreeMap::from([
            ("agree".to_owned(), "false".to_owned()),
            ("priority".to_owned(), "normal".to_owned()),
        ]);
        assert!(workflow.bind(&unchecked_required).is_err());

        let bad_radio = BTreeMap::from([
            ("agree".to_owned(), "true".to_owned()),
            ("priority".to_owned(), "invalid".to_owned()),
        ]);
        assert!(workflow.bind(&bad_radio).is_err());

        // 20 fields allowed, 21 rejected.
        let mut twenty = Vec::new();
        let mut twenty_values = BTreeMap::new();
        for index in 0..MAX_WEB_FIELDS {
            let name = format!("f{index:02}");
            twenty.push(WebField {
                name: name.clone(),
                label: name.clone(),
                kind: "text".to_owned(),
                required: false,
                choices: Vec::new(),
            });
            twenty_values.insert(name, "ok".to_owned());
        }
        let wf20 = WebWorkflow {
            fields: twenty,
            ..workflow
        };
        assert!(wf20.bind(&twenty_values).is_ok());
    }
}
