use std::{
    env,
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use agentic_core::{
    replay::{ReplayBrowser, SubmitResult},
    workflow::Field,
};
use agentic_service_fixture::Fixture;
use axum::{
    Router,
    response::{Html, Redirect},
    routing::get,
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

use super::{BrowserError, BrowserOptions, BrowserSession};

fn browser_options() -> BrowserOptions {
    BrowserOptions {
        chrome_executable: env::var_os("CHROMIUM_BIN").map(Into::into),
        ..BrowserOptions::default()
    }
}

#[tokio::test]
async fn reads_live_fixture_dom_and_cleans_up_browser_profile() {
    let fixture = Fixture::bind().await.unwrap();
    let url = format!("http://{}/", fixture.address().unwrap());
    let ledger = fixture.ledger();
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(fixture.serve(async {
        let _ = stopped.await;
    }));
    let browser = BrowserSession::launch(&url, browser_options())
        .await
        .unwrap();
    let profile = browser.profile.path().to_owned();
    assert!(profile.is_dir());

    let observation = browser.observe_form(&url).await;
    browser.close().await.unwrap();
    stop.send(()).unwrap();
    server.await.unwrap().unwrap();

    let observation = observation.unwrap();
    assert_eq!(observation.url, url);
    assert_eq!(observation.title, "Gửi yêu cầu hỗ trợ");
    assert_eq!(observation.form.id, "service-request");
    let fields: Vec<_> = observation
        .form
        .fields
        .iter()
        .map(|field| {
            (
                field.id.as_str(),
                field.name.as_str(),
                field.label.as_str(),
                field.required,
                field.disabled,
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("name", "name", "Tên", true, false),
            ("description", "description", "Nội dung", true, false),
        ]
    );
    assert!(ledger.submissions().is_empty());
    assert!(!profile.exists());
}

#[tokio::test]
async fn replaced_form_cannot_use_the_previous_approval() {
    let fixture = Fixture::bind().await.unwrap();
    let url = format!("http://{}/", fixture.address().unwrap());
    let ledger = fixture.ledger();
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(fixture.serve(async {
        let _ = stopped.await;
    }));
    let mut browser = BrowserSession::launch(&url, browser_options())
        .await
        .unwrap();
    browser.navigate_form().await.unwrap();
    browser.fill(Field::Name.id(), "An").await.unwrap();
    browser
        .fill(Field::Description.id(), "Đích thay đổi")
        .await
        .unwrap();
    let old_approval = browser.prepare_submit().await.unwrap();

    browser
        .page
        .evaluate_expression(
            "(() => { const form = document.querySelector('#service-request');\
         const replacement = form.cloneNode(true); form.replaceWith(replacement); })()",
        )
        .await
        .unwrap();
    assert!(matches!(
        browser.submit(&old_approval).await,
        Ok(SubmitResult::Changed)
    ));
    assert_eq!(ledger.attempts(), 0);

    browser.fill(Field::Name.id(), "An").await.unwrap();
    browser
        .fill(Field::Description.id(), "Đích thay đổi")
        .await
        .unwrap();
    let new_approval = browser.prepare_submit().await.unwrap();
    assert_eq!(old_approval, new_approval);
    assert!(matches!(
        browser.submit(&new_approval).await,
        Ok(SubmitResult::Dispatched)
    ));
    let receipt = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(receipt) = browser.read_receipt().await.ok().flatten() {
                return receipt;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(receipt.request_id, new_approval.request_id);
    assert_eq!(ledger.attempts(), 1);
    browser.close().await.unwrap();
    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn cross_origin_requests_and_redirects_do_not_reach_the_destination() {
    let outside_requests = Arc::new(AtomicUsize::new(0));
    let outside = Router::new().fallback({
        let outside_requests = Arc::clone(&outside_requests);
        move || async move {
            outside_requests.fetch_add(1, Ordering::SeqCst);
            ([("access-control-allow-origin", "*")], "outside")
        }
    });
    let (outside_address, outside_task) = serve(outside).await;
    let outside_url = format!("http://{outside_address}/resource");
    let redirect_hits = Arc::new(AtomicUsize::new(0));
    let allowed = Router::new()
        .route(
            "/",
            get(|| async { Html("<title>Origin test fixture</title>") }),
        )
        .route("/resource", get(|| async { "allowed" }))
        .route(
            "/redirect",
            get({
                let redirect_hits = Arc::clone(&redirect_hits);
                let outside_url = outside_url.clone();
                move || async move {
                    redirect_hits.fetch_add(1, Ordering::SeqCst);
                    Redirect::temporary(&outside_url)
                }
            }),
        );
    let (allowed_address, allowed_task) = serve(allowed).await;
    let allowed_url = format!("http://{allowed_address}/");
    let browser = BrowserSession::launch(&allowed_url, browser_options())
        .await
        .unwrap();
    let direct = browser.navigate(&outside_url).await;
    browser.navigate(&allowed_url).await.unwrap();

    let allowed_response: String = browser
        .page
        .evaluate_expression("fetch('/resource').then(response => response.text())")
        .await
        .unwrap()
        .into_value()
        .unwrap();
    let blocked_response: String = browser
        .page
        .evaluate_expression(format!(
            "fetch({outside_url:?}).then(response => response.text()).catch(() => 'blocked')"
        ))
        .await
        .unwrap()
        .into_value()
        .unwrap();
    let redirected = browser.navigate(&format!("{allowed_url}redirect")).await;

    browser.close().await.unwrap();
    allowed_task.abort();
    outside_task.abort();

    assert!(matches!(direct, Err(BrowserError::OriginNotAllowed)));
    assert_eq!(allowed_response, "allowed");
    assert_eq!(blocked_response, "blocked");
    assert!(redirected.is_err());
    assert_eq!(redirect_hits.load(Ordering::SeqCst), 1);
    assert_eq!(outside_requests.load(Ordering::SeqCst), 0);
}

async fn serve(router: Router) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (address, task)
}
