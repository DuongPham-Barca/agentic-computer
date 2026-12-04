use std::time::Duration;

use agentic_core::web_form::WebWorkflow;
use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use tokio::{sync::oneshot, time::timeout};

use super::{ApiError, Dashboard, Phase, Values, conflict};

#[derive(Serialize)]
pub(super) struct Correction {
    pub(super) workflow: WebWorkflow,
    pub(super) values: Values,
    pub(super) reasons: Vec<String>,
}

impl Dashboard {
    pub(super) async fn wait_for_correction(
        &self,
        id: u64,
        correction: Correction,
    ) -> Result<Values, String> {
        let (send, receive) = oneshot::channel();
        {
            let mut session = self.session();
            let view = session
                .current
                .as_mut()
                .filter(|view| view.id == id && view.active())
                .ok_or("Lượt chạy đã kết thúc.")?;
            view.phase = Phase::Correction;
            view.correction = Some(correction);
            view.revision += 1;
            // The previous response explicitly rejected these values.
            self.finish_submission(&mut session, false)
                .map_err(|error| error.to_string())?;
            session.correction = Some(send);
        }
        tokio::select! {
            () = self.stopping() => Err("CANCELLED: máy chủ demo đang dừng.".to_owned()),
            result = timeout(Duration::from_secs(120), receive) => match result {
                Ok(Ok(Some(values))) => Ok(values),
                Ok(Ok(None)) => Err("Đã dừng sửa dữ liệu.".to_owned()),
                _ => Err("Đã hết thời gian sửa dữ liệu.".to_owned()),
            },
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Update {
    id: u64,
    revision: u64,
    values: Option<Values>,
}

pub(super) async fn update(
    State(dash): State<Dashboard>,
    Json(update): Json<Update>,
) -> Result<StatusCode, ApiError> {
    let send = {
        let mut session = dash.session();
        let view = session
            .current
            .as_mut()
            .filter(|view| {
                view.id == update.id
                    && view.revision == update.revision
                    && view.phase == Phase::Correction
            })
            .ok_or_else(|| conflict("Phiên sửa dữ liệu đã thay đổi hoặc hết hạn."))?;
        if let Some(values) = &update.values {
            let correction = view
                .correction
                .as_ref()
                .ok_or_else(|| conflict("Phiên sửa dữ liệu đã hết hạn."))?;
            correction
                .workflow
                .bind(values)
                .map_err(|error| (StatusCode::BAD_REQUEST, error.to_owned()))?;
            if values == &correction.values {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Hãy sửa ít nhất một trường trước khi duyệt lại.".to_owned(),
                ));
            }
        }
        view.phase = Phase::Running;
        view.correction = None;
        session
            .correction
            .take()
            .ok_or_else(|| conflict("Phiên sửa dữ liệu đã hết hạn."))?
    };
    send.send(update.values)
        .map_err(|_| conflict("Phiên sửa dữ liệu đã hết hạn."))?;
    Ok(StatusCode::ACCEPTED)
}
