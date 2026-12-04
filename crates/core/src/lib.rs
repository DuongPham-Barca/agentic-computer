pub mod replay;
pub mod web_form;
pub mod workflow;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct DomObservation {
    pub url: String,
    pub title: String,
    pub form: FormObservation,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FormObservation {
    pub id: String,
    pub fields: Vec<FieldObservation>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FieldObservation {
    pub id: String,
    pub name: String,
    pub label: String,
    pub required: bool,
    pub disabled: bool,
}
