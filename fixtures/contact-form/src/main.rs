use std::{
    collections::HashSet,
    io,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect},
    routing::{get, post},
};
use clap::Parser;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

const CONTACT: &str =
    r#"<label for="contact">Họ tên liên hệ</label><input id="contact" name="contact" required>"#;
const EMAIL: &str =
    r#"<label for="mail">Email liên hệ</label><input id="mail" name="mail" type="email" required>"#;
const NOTE: &str =
    r#"<label for="note">Lời nhắn</label><textarea id="note" name="note" required></textarea>"#;
const THANKS: &str = "Đã nhận liên hệ của bạn";

#[derive(Parser)]
#[command(about = "Serve the local contact form used to demonstrate URL workflows")]
struct Args {
    /// Loopback port. Use 0 to choose a free port.
    #[arg(long, default_value_t = 0)]
    port: u16,
}

type FixtureState = Arc<Mutex<Ledger>>;

#[derive(Default)]
struct Ledger {
    tokens: HashSet<String>,
    views: usize,
    attempts: usize,
    submissions: Vec<Submission>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Submission {
    contact: String,
    mail: String,
    note: String,
}

#[derive(Deserialize)]
struct ContactForm {
    csrf: String,
    #[serde(flatten)]
    submission: Submission,
}

#[derive(Serialize)]
struct LedgerView {
    views: usize,
    attempts: usize,
    submissions: Vec<Submission>,
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, Args::parse().port)).await?;
    println!("http://{}/intake", listener.local_addr()?);
    let routes = Router::new()
        .route("/intake", get(intake))
        .route("/send", post(send_contact))
        .route("/thanks", get(|| async { receipt(THANKS) }))
        .route(
            "/no-confirmation",
            get(|| async { receipt("Trang đã tải.") }),
        )
        .route("/ledger", get(ledger_view))
        .with_state(FixtureState::default());
    axum::serve(listener, routes)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}

async fn intake(State(state): State<FixtureState>) -> impl IntoResponse {
    let token = format!("{:032x}", rand::random::<u128>());
    let fields = {
        let mut ledger = state.lock().expect("contact fixture ledger poisoned");
        ledger.views += 1;
        ledger.tokens.insert(token.clone());
        if ledger.views.is_multiple_of(2) {
            [CONTACT, EMAIL, NOTE]
        } else {
            [NOTE, EMAIL, CONTACT]
        }
    };
    let form = include_str!("intake.html")
        .replace("__FIELDS__", &fields.join("\n"))
        .replace("__TOKEN__", &token);
    (
        [
            (header::CACHE_CONTROL, "no-store".to_owned()),
            (
                header::SET_COOKIE,
                format!("session={token}; Path=/; HttpOnly; SameSite=Lax"),
            ),
        ],
        Html(form),
    )
}

async fn send_contact(
    State(state): State<FixtureState>,
    headers: HeaderMap,
    form: Result<Form<ContactForm>, axum::extract::rejection::FormRejection>,
) -> Result<Redirect, (StatusCode, &'static str)> {
    let mut ledger = state.lock().expect("contact fixture ledger poisoned");
    ledger.attempts += 1;
    let Form(form) = form.map_err(|error| (error.status(), "Dữ liệu không hợp lệ."))?;
    let session = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|cookies| cookies.split(';'))
        .find_map(|cookie| cookie.trim().strip_prefix("session="));
    if session != Some(form.csrf.as_str()) || !ledger.tokens.remove(&form.csrf) {
        return Err((StatusCode::FORBIDDEN, "Phiên biểu mẫu không hợp lệ."));
    }
    let mut submission = form.submission;
    if [&submission.contact, &submission.mail, &submission.note]
        .iter()
        .any(|value| value.trim().is_empty())
    {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "Vui lòng điền đủ thông tin.",
        ));
    }
    submission.note = submission.note.replace("\r\n", "\n");
    let next = if submission.note == "Bỏ dòng xác nhận" {
        "/no-confirmation"
    } else {
        "/thanks"
    };
    ledger.submissions.push(submission);
    Ok(Redirect::to(next))
}

fn receipt(heading: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html><html lang="vi"><meta charset="utf-8"><title>Form liên hệ dự án</title><main><h1>{heading}</h1></main></html>"#
    ))
}

async fn ledger_view(State(state): State<FixtureState>) -> impl IntoResponse {
    let ledger = state.lock().expect("contact fixture ledger poisoned");
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(LedgerView {
            views: ledger.views,
            attempts: ledger.attempts,
            submissions: ledger.submissions.clone(),
        }),
    )
}
