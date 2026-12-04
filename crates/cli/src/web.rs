mod correction;
mod external;
mod journal;
mod library;

use std::{
    collections::BTreeMap,
    error::Error,
    fs, io,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};

use agentic_browser_cdp::{
    BrowserOptions, BrowserSession,
    web_form::{confirmation_text, form_url},
};
use agentic_core::{
    replay::{ApprovalDecision, ApprovalRequest, ReplayOptions, ReplayReport},
    workflow::Workflow,
};
use agentic_planner::PlannerError;
use agentic_service_fixture::Fixture;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{
        Method, StatusCode,
        header::{
            CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST,
            ORIGIN, X_CONTENT_TYPE_OPTIONS,
        },
    },
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use clap::Args;
use serde::{Deserialize, Serialize};
use tokio::{
    net::TcpListener,
    sync::{oneshot, watch},
    task::JoinHandle,
};

use crate::{
    BrowserArgs,
    plan::{Planner, Provider, WorkflowOutput, prepare_workflow, publish_workflow},
    run::{Run, cancellation},
};

type Values = BTreeMap<String, String>;
type ApiError = (StatusCode, String);

type RunResult = Result<(ReplayReport, Option<WorkflowFile>), String>;

use self::{
    external::ExternalTask,
    journal::{DUPLICATE, Journal, Reservation},
    library::{SavedWorkflow, WorkflowFile},
};

#[derive(Args)]
pub(crate) struct WebArgs {
    /// Listen on this loopback port. Use 0 to select a free port.
    #[arg(long, default_value_t = 0)]
    port: u16,

    /// Permit HTTP forms on this explicit 127.0.0.1 port.
    #[arg(long)]
    allow_local_form: Option<u16>,

    #[command(flatten)]
    browser: BrowserArgs,
}

pub(crate) async fn serve(args: WebArgs) -> Result<(), Box<dyn Error>> {
    let workflows = library::load(std::path::Path::new(".agentic/web/workflows"))?;
    let journal = Journal::open(PathBuf::from(".agentic/web/pending-submissions"))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port)).await?;
    let address = listener.local_addr()?;
    let fixture = Fixture::bind().await?;
    let target = format!("http://{}/", fixture.address()?);
    let (stop_fixture, fixture_shutdown) = oneshot::channel();
    let fixture_task = tokio::spawn(fixture.serve(async {
        let _ = fixture_shutdown.await;
    }));
    let (stop_runs, shutdown) = watch::channel(false);
    if args.allow_local_form == Some(address.port()) {
        return Err("The dashboard port cannot also be used as a form port".into());
    }
    let dashboard = Dashboard::new(
        address,
        target,
        args.allow_local_form,
        args.browser.into(),
        shutdown,
        journal,
        workflows,
    );
    println!("http://{address}/");
    let shutdown_signal = stop_runs.clone();
    let result = axum::serve(listener, dashboard.router())
        .with_graceful_shutdown(async move {
            cancellation().await;
            let _ = shutdown_signal.send(true);
        })
        .await;
    let _ = stop_runs.send(true);
    let worker = dashboard.session().worker.take();
    if let Some(worker) = worker
        && let Err(error) = worker.await
    {
        eprintln!("Demo worker stopped: {error}");
    }
    let _ = stop_fixture.send(());
    fixture_task.await??;
    result?;
    Ok(())
}

#[derive(Clone)]
struct Dashboard(Arc<DashboardInner>);

struct DashboardInner {
    host: String,
    origin: String,
    target: String,
    local_form_port: Option<u16>,
    browser: BrowserOptions,
    shutdown: watch::Receiver<bool>,
    journal: Journal,
    session: Mutex<Session>,
}

#[derive(Default)]
struct Session {
    next_id: u64,
    current: Option<RunView>,
    workflows: BTreeMap<String, SavedWorkflow>,
    selected: Option<String>,
    last_replay: Option<ReplayReport>,
    decision: Option<oneshot::Sender<ApprovalDecision>>,
    correction: Option<oneshot::Sender<Option<Values>>>,
    submitted: Option<Reservation>,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    fn workflow(&self) -> Option<&SavedWorkflow> {
        self.selected.as_ref().and_then(|id| self.workflows.get(id))
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Plan,
    Replay,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Running,
    Approval,
    Correction,
    Verified,
    Stopped,
}

#[derive(Serialize)]
struct RunView {
    id: u64,
    run_id: Option<String>,
    kind: Kind,
    phase: Phase,
    model_calls: Option<u8>,
    approval: Option<ApprovalRequest>,
    correction: Option<correction::Correction>,
    revision: u64,
    report: Option<ReplayReport>,
    error: Option<String>,
}

impl RunView {
    fn active(&self) -> bool {
        matches!(
            self.phase,
            Phase::Running | Phase::Approval | Phase::Correction
        )
    }
}

impl Dashboard {
    fn new(
        address: SocketAddr,
        target: String,
        local_form_port: Option<u16>,
        browser: BrowserOptions,
        shutdown: watch::Receiver<bool>,
        journal: Journal,
        workflows: BTreeMap<String, SavedWorkflow>,
    ) -> Self {
        Self(Arc::new(DashboardInner {
            host: address.to_string(),
            origin: format!("http://{address}"),
            target,
            local_form_port,
            browser,
            shutdown,
            journal,
            session: Mutex::new(Session {
                workflows,
                ..Session::default()
            }),
        }))
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.0.session.lock().expect("web dashboard mutex poisoned")
    }

    async fn stopping(&self) {
        let _ = self.0.shutdown.clone().wait_for(|stopping| *stopping).await;
    }

    fn router(&self) -> Router {
        Router::new()
            .route("/", get(|| async { Html(include_str!("web/index.html")) }))
            .route(
                "/app.css",
                get(|| async {
                    (
                        [(CONTENT_TYPE, "text/css; charset=utf-8")],
                        include_str!("web/app.css"),
                    )
                }),
            )
            .route(
                "/app.js",
                get(|| async {
                    (
                        [(CONTENT_TYPE, "text/javascript; charset=utf-8")],
                        include_str!("web/app.js"),
                    )
                }),
            )
            .route("/api/state", get(state))
            .route("/api/plan", post(start_plan))
            .route("/api/replay", post(start_replay))
            .route("/api/decision", post(decide))
            .route("/api/correct", post(correction::update))
            .route("/api/workflow", get(download))
            .route("/api/workflows/select", post(select_workflow))
            .layer(middleware::from_fn_with_state(self.clone(), local_request))
            .with_state(self.clone())
    }

    fn finish_submission(&self, session: &mut Session, unknown: bool) -> io::Result<()> {
        if let Some(entry) = session.submitted.take() {
            self.0.journal.finish(entry, unknown)?;
        }
        Ok(())
    }

    async fn approval(
        self,
        id: u64,
        model_calls: u8,
        request: ApprovalRequest,
    ) -> io::Result<ApprovalDecision> {
        let (send, receive) = oneshot::channel();
        {
            let mut session = self.session();
            // A repeated approval in this same run means the old snapshot was invalidated.
            self.finish_submission(&mut session, false)?;
            if self.0.journal.contains(&request)? {
                return Err(io::Error::other(DUPLICATE));
            }
            let view = session
                .current
                .as_mut()
                .filter(|view| view.id == id && view.active())
                .ok_or_else(|| io::Error::other("web run is no longer active"))?;
            view.phase = Phase::Approval;
            view.model_calls = Some(model_calls);
            view.approval = Some(request);
            view.revision += 1;
            session.decision = Some(send);
        }
        receive.await.map_err(io::Error::other)
    }
}

async fn local_request(State(dash): State<Dashboard>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    if headers.get(HOST).and_then(|value| value.to_str().ok()) != Some(dash.0.host.as_str())
        || (request.method() == Method::POST
            && headers.get(ORIGIN).and_then(|value| value.to_str().ok())
                != Some(dash.0.origin.as_str()))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert(X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(
        CONTENT_SECURITY_POLICY,
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
            .parse()
            .unwrap(),
    );
    response
}

#[derive(Serialize)]
struct Snapshot<'a> {
    target: &'a str,
    local_form_port: Option<u16>,
    current: &'a Option<RunView>,
    workflow: Option<&'a SavedWorkflow>,
    workflows: Vec<library::WorkflowSummary<'a>>,
    unresolved: Vec<journal::Submission>,
    last_replay: &'a Option<ReplayReport>,
}

async fn state(State(dash): State<Dashboard>) -> Result<Response, ApiError> {
    let session = dash.session();
    let unresolved = dash
        .0
        .journal
        .list(session.submitted.as_ref())
        .map_err(storage_error)?;
    Ok(Json(Snapshot {
        target: &dash.0.target,
        local_form_port: dash.0.local_form_port,
        current: &session.current,
        workflow: session.workflow(),
        workflows: session
            .workflows
            .values()
            .rev()
            .map(SavedWorkflow::summary)
            .collect(),
        unresolved,
        last_replay: &session.last_replay,
    })
    .into_response())
}

#[derive(Deserialize)]
struct Selection {
    id: String,
}

async fn select_workflow(
    State(dash): State<Dashboard>,
    Json(selection): Json<Selection>,
) -> Result<StatusCode, ApiError> {
    let mut session = dash.session();
    if session.current.as_ref().is_some_and(RunView::active) {
        return Err(conflict("Đang có một lượt chạy. Hãy xử lý lượt đó trước."));
    }
    if !session.workflows.contains_key(&selection.id) {
        return Err((
            StatusCode::NOT_FOUND,
            "Không tìm thấy workflow trong thư viện.".to_owned(),
        ));
    }
    if session.selected.as_deref() != Some(&selection.id) {
        session.selected = Some(selection.id);
        session.current = None;
        session.last_replay = None;
    }
    Ok(StatusCode::NO_CONTENT)
}

fn storage_error(error: io::Error) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("Không truy cập được dữ liệu dashboard: {error}"),
    )
}

#[derive(Deserialize)]
struct Prompt {
    request: String,
    url: Option<String>,
    success_text: Option<String>,
}

#[derive(Deserialize)]
struct Parameters {
    requester: String,
    message: String,
    workflow_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ReplayData {
    External {
        values: Values,
        workflow_id: Option<String>,
    },
    Fixture(Parameters),
}

enum Task {
    Plan(String),
    Replay(Parameters, PathBuf),
    External(ExternalTask),
}

async fn start_plan(
    State(dash): State<Dashboard>,
    Json(prompt): Json<Prompt>,
) -> Result<StatusCode, ApiError> {
    check_text(&prompt.request, 4_000)?;
    let task = match prompt
        .url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        None => Task::Plan(prompt.request),
        Some(url) => {
            let url = form_url(url, dash.0.local_form_port)
                .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
            let success_text =
                confirmation_text(prompt.success_text.as_deref().unwrap_or_default())
                    .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
            Task::External(ExternalTask::Plan {
                prompt: prompt.request,
                url,
                success_text,
            })
        }
    };
    start(dash, Kind::Plan, |_| Ok(task))
}

async fn start_replay(
    State(dash): State<Dashboard>,
    Json(data): Json<ReplayData>,
) -> Result<StatusCode, ApiError> {
    start(dash, Kind::Replay, |session| {
        let saved = session
            .workflow()
            .ok_or_else(|| conflict("Hãy chọn workflow trong thư viện hoặc tạo workflow mới."))?;
        let workflow_id = match &data {
            ReplayData::External { workflow_id, .. } => workflow_id,
            ReplayData::Fixture(parameters) => &parameters.workflow_id,
        };
        if workflow_id.as_ref().is_some_and(|id| id != &saved.id) {
            return Err(conflict(
                "Workflow đã thay đổi. Hãy kiểm tra lựa chọn trước khi chạy lại.",
            ));
        }
        let path = saved.file.path.clone();
        match (data, &saved.file.web) {
            (ReplayData::External { values, .. }, Some(workflow)) => {
                workflow
                    .bind(&values)
                    .map_err(|error| (StatusCode::BAD_REQUEST, error.to_owned()))?;
                Ok(Task::External(ExternalTask::Replay { values, path }))
            }
            (ReplayData::Fixture(parameters), None) => {
                check_text(&parameters.requester, 100)?;
                check_text(&parameters.message, 4000)?;
                Ok(Task::Replay(parameters, path))
            }
            _ => Err(conflict(
                "Workflow đã thay đổi. Hãy tải lại dữ liệu trên trang.",
            )),
        }
    })
}

fn check_text(value: &str, max_chars: usize) -> Result<(), ApiError> {
    if value.trim().is_empty() || value.chars().count() > max_chars {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Nhập từ 1 đến {max_chars} ký tự."),
        ));
    }
    Ok(())
}

fn conflict(message: &str) -> ApiError {
    (StatusCode::CONFLICT, message.to_owned())
}

fn start(
    dash: Dashboard,
    kind: Kind,
    task: impl FnOnce(&Session) -> Result<Task, ApiError>,
) -> Result<StatusCode, ApiError> {
    if *dash.0.shutdown.borrow() {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "Demo đang dừng.".to_owned(),
        ));
    }
    let mut session = dash.session();
    if session.current.as_ref().is_some_and(RunView::active) {
        return Err(conflict("Đang có một lượt chạy. Hãy xử lý lượt đó trước."));
    }
    let task = task(&session)?;
    session.next_id += 1;
    let id = session.next_id;
    session.current = Some(RunView {
        id,
        run_id: None,
        kind,
        phase: Phase::Running,
        model_calls: match kind {
            Kind::Plan => None,
            Kind::Replay => Some(0),
        },
        approval: None,
        correction: None,
        revision: 0,
        report: None,
        error: None,
    });
    session.worker = Some(tokio::spawn(execute(dash.clone(), id, task)));
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct Decision {
    id: u64,
    revision: u64,
    approve: bool,
}

async fn decide(
    State(dash): State<Dashboard>,
    Json(decision): Json<Decision>,
) -> Result<StatusCode, ApiError> {
    let mut session = dash.session();
    let view = session
        .current
        .as_ref()
        .filter(|view| {
            view.id == decision.id
                && view.revision == decision.revision
                && view.phase == Phase::Approval
        })
        .ok_or_else(|| conflict("Phiếu duyệt đã thay đổi hoặc hết hạn."))?;
    if session
        .decision
        .as_ref()
        .is_none_or(oneshot::Sender::is_closed)
    {
        return Err(conflict("Phiếu duyệt đã hết hạn."));
    }
    let (decision, reservation) = if decision.approve {
        let request = view
            .approval
            .as_ref()
            .ok_or_else(|| conflict("Phiếu duyệt đã hết hạn."))?;
        let run_id = view
            .run_id
            .as_deref()
            .ok_or_else(|| conflict("Lượt chạy chưa sẵn sàng."))?;
        let reservation = dash.0.journal.reserve(request, run_id).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                conflict(DUPLICATE)
            } else {
                storage_error(error)
            }
        })?;
        (ApprovalDecision::Approve, Some(reservation))
    } else {
        (ApprovalDecision::Reject, None)
    };
    let send = session
        .decision
        .take()
        .expect("decision was checked under the session lock");
    session.submitted = reservation;
    if send.send(decision).is_err() {
        dash.finish_submission(&mut session, false)
            .map_err(storage_error)?;
        return Err(conflict("Phiếu duyệt đã hết hạn."));
    }
    let view = session
        .current
        .as_mut()
        .expect("approval was checked under the session lock");
    view.phase = Phase::Running;
    view.approval = None;
    Ok(StatusCode::ACCEPTED)
}

async fn download(State(dash): State<Dashboard>) -> Result<Response, ApiError> {
    let path = dash
        .session()
        .workflow()
        .map(|workflow| workflow.file.path.clone())
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Chưa có workflow.".to_owned()))?;
    let content =
        fs::read(&path).map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    Ok((
        [
            (CONTENT_TYPE, "application/json"),
            (
                CONTENT_DISPOSITION,
                "attachment; filename=\"agentic.workflow.json\"",
            ),
        ],
        content,
    )
        .into_response())
}

async fn execute(dash: Dashboard, id: u64, task: Task) {
    let mut run = match Run::open(None) {
        Ok(run) => run,
        Err(error) => {
            finish(&dash, id, 0, Err(error.to_string()));
            return;
        }
    };
    if let Some(view) = dash.session().current.as_mut().filter(|view| view.id == id) {
        view.run_id = Some(run.id().to_owned());
    }
    let result = match task {
        Task::External(task) => external::execute(&dash, id, task, &mut run).await,
        task => execute_browser(&dash, id, task, &mut run).await,
    };
    finish(&dash, id, run.model_calls(), result);
}

fn finish(dash: &Dashboard, id: u64, model_calls: u8, result: RunResult) {
    let mut session = dash.session();
    let Some(view) = session.current.as_mut().filter(|view| view.id == id) else {
        return;
    };
    view.approval = None;
    view.correction = None;
    view.model_calls = Some(model_calls);
    let unknown = result
        .as_ref()
        .is_err_and(|error| error.starts_with("OUTCOME_UNKNOWN:"));
    let result = result.and_then(|(report, file)| {
        let saved = file
            .map(|file| SavedWorkflow::published(file, &report))
            .transpose()
            .map_err(|error| error.to_string())?;
        Ok((report, saved))
    });
    match result {
        Ok((report, saved)) => {
            view.phase = Phase::Verified;
            view.report = Some(report.clone());
            if let Some(saved) = saved {
                session.selected = Some(saved.id.clone());
                session.workflows.insert(saved.id.clone(), saved);
                session.last_replay = None;
            } else {
                session.last_replay = Some(report);
            }
        }
        Err(error) => {
            view.phase = Phase::Stopped;
            view.error = Some(error);
        }
    }
    if let Err(error) = dash.finish_submission(&mut session, unknown) {
        eprintln!("Không cập nhật được sổ gửi: {error}");
    }
    session.decision = None;
    session.correction = None;
}

async fn execute_browser(dash: &Dashboard, id: u64, task: Task, run: &mut Run) -> RunResult {
    let url = &dash.0.target;
    let mut browser = BrowserSession::launch(url, dash.0.browser.clone())
        .await
        .map_err(|error| error.to_string())?;
    let result = execute_task(dash, id, task, run, &mut browser).await;
    if let Err(error) = browser.close().await {
        eprintln!("Could not close demo Chromium: {error}");
    }
    result
}

async fn execute_task(
    dash: &Dashboard,
    id: u64,
    task: Task,
    run: &mut Run,
    browser: &mut BrowserSession,
) -> RunResult {
    let (workflow, output) = match task {
        Task::Plan(prompt) => {
            let planner =
                Planner::configured(Provider::Local).map_err(|error| error.to_string())?;
            let path =
                PathBuf::from(".agentic/web/workflows").join(format!("{}.workflow.json", run.id()));
            let mut output = WorkflowOutput::new(&path, None).map_err(|error| error.to_string())?;
            let planned = tokio::select! {
                () = dash.stopping() => {
                    let _ = run.stopped("CANCELLED");
                    return Err("CANCELLED: máy chủ demo đang dừng.".to_owned());
                }
                result = prepare_workflow(&dash.0.target, &prompt, &planner, &mut output, browser, run) => result,
            };
            let workflow = match planned {
                Ok(workflow) => workflow,
                Err(error) => {
                    let _ = run.stopped("PLANNER_ERROR");
                    let message = match error.downcast_ref::<PlannerError>() {
                        Some(PlannerError::Unsupported) => {
                            "Qwen chưa đọc được đủ tên và nội dung. Hãy thử theo câu mẫu trong ô yêu cầu.".to_owned()
                        }
                        Some(PlannerError::Transport) => {
                            "Không kết nối được Qwen local. Hãy kiểm tra llama.cpp trong WSL.".to_owned()
                        }
                        _ => error.to_string(),
                    };
                    return Err(message);
                }
            };
            (workflow, Some(output))
        }
        Task::Replay(parameters, path) => {
            let workflow: Workflow =
                serde_json::from_str(&fs::read_to_string(path).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            let workflow = workflow
                .bind(BTreeMap::from([
                    ("requester".to_owned(), parameters.requester),
                    ("message".to_owned(), parameters.message),
                ]))
                .map_err(|error| error.to_string())?;
            (workflow, None)
        }
        Task::External(_) => unreachable!("external forms have their own adapter"),
    };
    let model_calls = run.model_calls();
    let report = run
        .execute_with_approval(
            &workflow,
            browser,
            ReplayOptions::default(),
            |request| dash.clone().approval(id, model_calls, request),
            dash.stopping(),
        )
        .await
        .map_err(|error| error.to_string())?;
    let path = output
        .map(|output| publish_workflow(output, &report, run))
        .transpose()
        .map_err(|error| error.to_string())?;
    Ok((report, path.map(|path| WorkflowFile { path, web: None })))
}
