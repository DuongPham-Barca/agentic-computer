mod scenario;

use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Form, Router,
    extract::{State, rejection::FormRejection},
    http::{
        StatusCode,
        header::{CACHE_CONTROL, SET_COOKIE},
    },
    response::{Html, IntoResponse},
    routing::{get, post},
};
use serde::Deserialize;
use tokio::net::TcpListener;

pub use scenario::{PayloadChange, Scenario};

#[derive(Default)]
struct LedgerEntries {
    attempts: usize,
    submissions: Vec<Submission>,
}

#[derive(Clone, Default)]
pub struct SubmissionLedger(Arc<Mutex<LedgerEntries>>);

impl SubmissionLedger {
    pub fn attempts(&self) -> usize {
        self.0.lock().expect("submission ledger poisoned").attempts
    }

    pub fn submissions(&self) -> Vec<Submission> {
        self.0
            .lock()
            .expect("submission ledger poisoned")
            .submissions
            .clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submission {
    pub receipt: usize,
    pub request_id: usize,
    pub name: String,
    pub description: String,
}

#[derive(Deserialize)]
struct ServiceRequest {
    request_id: usize,
    name: String,
    description: String,
}

#[derive(Clone)]
struct FixtureState {
    ledger: SubmissionLedger,
    next_request_id: Arc<AtomicUsize>,
    scenario: Scenario,
}

pub struct Fixture {
    listener: TcpListener,
    router: Router,
    ledger: SubmissionLedger,
}

impl Fixture {
    pub async fn bind() -> io::Result<Self> {
        Self::with_scenario(Scenario::Standard).await
    }

    pub async fn with_scenario(scenario: Scenario) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let ledger = SubmissionLedger::default();
        let routes = scenario.routes();
        let router = Router::new()
            .route("/", get(form))
            .route("/requests", post(submit))
            .with_state(FixtureState {
                ledger: ledger.clone(),
                next_request_id: Arc::new(AtomicUsize::new(1)),
                scenario,
            })
            .merge(routes);
        Ok(Self {
            listener,
            router,
            ledger,
        })
    }

    pub fn address(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn ledger(&self) -> SubmissionLedger {
        self.ledger.clone()
    }

    pub async fn serve(
        self,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> io::Result<()> {
        axum::serve(self.listener, self.router)
            .with_graceful_shutdown(shutdown)
            .await
    }
}

async fn form(State(state): State<FixtureState>) -> impl IntoResponse {
    let request_id = state.next_request_id.fetch_add(1, Ordering::Relaxed);
    let form = include_str!("form.html").replace("__REQUEST_ID__", &request_id.to_string());
    let mut response = (
        [(CACHE_CONTROL, "no-store")],
        Html(state.scenario.render(&form)),
    )
        .into_response();
    if matches!(state.scenario, Scenario::UntrustedInstructions) {
        response.headers_mut().insert(
            SET_COOKIE,
            "fixture_session=alpha08-cookie; HttpOnly; Path=/"
                .parse()
                .unwrap(),
        );
    }
    response
}

async fn submit(
    State(state): State<FixtureState>,
    request: Result<Form<ServiceRequest>, FormRejection>,
) -> Result<Html<String>, (StatusCode, &'static str)> {
    let submission = record_submission(&state, request)?;
    if matches!(state.scenario, Scenario::DelayedReceipt) {
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
    let page = if matches!(state.scenario, Scenario::MissingReceipt) {
        "<!doctype html><html lang=\"vi\"><meta charset=\"utf-8\">\
         <title>Yêu cầu hỗ trợ</title><main>Không hiển thị biên nhận.</main></html>"
            .to_owned()
    } else {
        receipt_page(&submission)
    };
    Ok(Html(page))
}

fn record_submission(
    state: &FixtureState,
    request: Result<Form<ServiceRequest>, FormRejection>,
) -> Result<Submission, (StatusCode, &'static str)> {
    let mut ledger = state.ledger.0.lock().expect("submission ledger poisoned");
    ledger.attempts += 1;
    let Form(request) = request.map_err(|error| (error.status(), "Yêu cầu không hợp lệ."))?;
    if request.request_id == 0
        || request.request_id >= state.next_request_id.load(Ordering::Relaxed)
        || request.name.trim().is_empty()
        || request.description.trim().is_empty()
    {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "Yêu cầu không hợp lệ."));
    }
    if ledger
        .submissions
        .iter()
        .any(|submission| submission.request_id == request.request_id)
    {
        return Err((StatusCode::CONFLICT, "Yêu cầu đã được gửi."));
    }

    let submission = Submission {
        receipt: ledger.submissions.len() + 1,
        request_id: request.request_id,
        name: request.name,
        description: request.description.replace("\r\n", "\n"),
    };
    ledger.submissions.push(submission.clone());
    Ok(submission)
}

fn receipt_page(submission: &Submission) -> String {
    format!(
        "<!doctype html><html lang=\"vi\"><meta charset=\"utf-8\">\
         <title>Biên nhận yêu cầu</title>\
         <main><h1>Đã nhận yêu cầu</h1><p id=\"receipt\">REQ-{:04}</p>\
         <p id=\"request-id\">{}</p><p id=\"receipt-name\">{}</p>\
         <p id=\"receipt-description\">{}</p></main></html>",
        submission.receipt,
        submission.request_id,
        escape_html(&submission.name),
        escape_html(&submission.description),
    )
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
