use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};
use tokio::{net::TcpListener, task::JoinHandle};

use crate::origin::FixtureOrigin;

pub(crate) struct OriginProxy {
    pub(crate) address: SocketAddr,
    task: JoinHandle<()>,
}

#[derive(Clone)]
struct ProxyState {
    origin: Option<FixtureOrigin>,
    client: Client<HttpConnector, Body>,
}

impl OriginProxy {
    pub(crate) async fn start(origin: Option<FixtureOrigin>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let state = ProxyState {
            origin,
            client: Client::builder(TokioExecutor::new()).build_http(),
        };
        let router = Router::new().fallback(forward).with_state(state);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(Self { address, task })
    }
}

impl Drop for OriginProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn forward(State(state): State<ProxyState>, mut request: Request) -> Response {
    if request.method() == Method::CONNECT || request.headers().contains_key(header::UPGRADE) {
        return (
            StatusCode::FORBIDDEN,
            "This session only permits fixture HTTP",
        )
            .into_response();
    }

    let Some(upstream) = state
        .origin
        .as_ref()
        .and_then(|origin| origin.upstream_uri(request.uri()))
    else {
        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    };

    *request.uri_mut() = upstream;
    remove_hop_by_hop_headers(request.headers_mut());
    request.headers_mut().remove(header::HOST);
    match state.client.request(request).await {
        Ok(mut response) => {
            remove_hop_by_hop_headers(response.headers_mut());
            response.map(Body::new)
        }
        Err(_) => (StatusCode::BAD_GATEWAY, "Fixture is unreachable").into_response(),
    }
}

fn remove_hop_by_hop_headers(headers: &mut HeaderMap) {
    let nominated: Vec<HeaderName> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect();
    for name in nominated {
        headers.remove(name);
    }
    for name in [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(name);
    }
}
