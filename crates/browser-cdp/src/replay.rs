use agentic_core::replay::{ApprovalRequest, Receipt, ReplayBrowser, SubmitResult};
use chromiumoxide::{
    cdp::js_protocol::runtime::{CallArgument, CallFunctionOnParams},
    error::CdpError,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{BrowserError, BrowserSession};

impl ReplayBrowser for BrowserSession {
    type Error = BrowserError;

    async fn navigate_form(&mut self) -> Result<(), Self::Error> {
        self.navigate(self.fixture_root.as_str()).await
    }

    async fn fill(&mut self, field: &str, value: &str) -> Result<(), Self::Error> {
        let _: bool = self
            .call("fill", json!({ "field": field, "value": value }))
            .await?;
        Ok(())
    }

    async fn prepare_submit(&mut self) -> Result<ApprovalRequest, Self::Error> {
        self.call("prepare", Value::Null).await
    }

    async fn submit(&mut self, approval: &ApprovalRequest) -> Result<SubmitResult, Self::Error> {
        let sent: bool = self
            .call(
                "submit",
                serde_json::to_value(approval).map_err(CdpError::from)?,
            )
            .await?;
        Ok(if sent {
            SubmitResult::Dispatched
        } else {
            SubmitResult::Changed
        })
    }

    async fn read_receipt(&mut self) -> Result<Option<Receipt>, Self::Error> {
        self.call("receipt", Value::Null).await
    }
}

impl BrowserSession {
    async fn call<T: DeserializeOwned>(
        &self,
        operation: &str,
        input: Value,
    ) -> Result<T, BrowserError> {
        let arguments = [
            json!(operation),
            input,
            json!(self.fixture_root.origin().ascii_serialization()),
        ];
        let mut call =
            CallFunctionOnParams::builder().function_declaration(include_str!("replay_form.js"));
        for value in arguments {
            call = call.argument(CallArgument::builder().value(value).build());
        }
        let call = call.build().map_err(BrowserError::Configuration)?;
        let result = self.page.evaluate_function(call).await?;
        Ok(result.into_value().map_err(CdpError::from)?)
    }
}
