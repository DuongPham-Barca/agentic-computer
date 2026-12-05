use std::{
    collections::BTreeMap,
    env, fs, io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use agentic_browser_cdp::{
    BrowserOptions, BrowserSession,
    web_form::{WebFormSession, WebFormTarget, confirmation_text, form_url},
};
use agentic_core::{
    replay::{ApprovalDecision, ApprovalRequest, ReplayError, ReplayOptions, ReplayReport},
    web_form::{ConfirmationMode, WebWorkflow},
    workflow::Workflow,
};
use agentic_engine::{
    audit::{RunSession, WorkflowOutput, publish_workflow},
    journal::{DUPLICATE, Journal, Reservation, Submission},
    library::{SavedWorkflow, WorkflowFile, WorkflowLibrary},
    reconcile_journal_entry,
};
use agentic_planner::{
    ConfiguredPlanner, LlmPlanner, Plan, PlanResponse, PlannerError, ProviderKind,
};
use agentic_service_fixture::Fixture;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{
    sync::{Notify, oneshot},
    time::timeout,
};
use url::Url;

const STATE_EVENT: &str = "desktop:state";

type Values = BTreeMap<String, String>;
type RunResult = Result<(ReplayReport, Option<WorkflowFile>), String>;

#[derive(Clone)]
struct DesktopApp(Arc<DesktopInner>);

struct DesktopInner {
    app: AppHandle,
    target: String,
    local_form_port: Option<u16>,
    browser: BrowserOptions,
    library: WorkflowLibrary,
    journal: Journal,
    session: Mutex<Session>,
}

struct Session {
    provider: ProviderKind,
    next_id: u64,
    current: Option<RunView>,
    workflows: BTreeMap<String, SavedWorkflow>,
    selected: Option<String>,
    last_replay: Option<ReplayReport>,
    decision: Option<oneshot::Sender<ApprovalDecision>>,
    correction: Option<oneshot::Sender<Option<Values>>>,
    cancel: Option<Arc<Notify>>,
    submitted: Option<Reservation>,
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

#[derive(Clone, Serialize)]
struct CorrectionView {
    workflow: WebWorkflow,
    values: Values,
    reasons: Vec<String>,
}

#[derive(Clone, Serialize)]
struct RunView {
    id: u64,
    run_id: Option<String>,
    kind: Kind,
    phase: Phase,
    model_calls: Option<u8>,
    approval: Option<ApprovalRequest>,
    correction: Option<CorrectionView>,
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

#[derive(Serialize)]
struct ProviderStatus {
    selected: ProviderKind,
    openai_configured: bool,
}

#[derive(Serialize)]
struct WorkflowListItem {
    id: String,
    display_name: Option<String>,
    target: Option<String>,
}

#[derive(Serialize)]
struct DesktopSnapshot {
    target: String,
    local_form_port: Option<u16>,
    provider: ProviderStatus,
    current: Option<RunView>,
    workflow: Option<SavedWorkflow>,
    workflows: Vec<WorkflowListItem>,
    unresolved: Vec<Submission>,
    last_replay: Option<ReplayReport>,
}

enum Task {
    PlanFixture {
        prompt: String,
        provider: ProviderKind,
    },
    ReplayFixture {
        requester: String,
        message: String,
        path: PathBuf,
    },
    PlanExternal {
        prompt: String,
        provider: ProviderKind,
        url: Url,
        success_text: String,
        confirmation_mode: ConfirmationMode,
    },
    ReplayExternal {
        values: Values,
        path: PathBuf,
    },
}

impl DesktopApp {
    fn session(&self) -> MutexGuard<'_, Session> {
        self.0
            .session
            .lock()
            .expect("desktop session mutex poisoned")
    }

    fn snapshot(&self) -> Result<DesktopSnapshot, String> {
        let session = self.session();
        let unresolved = self
            .0
            .journal
            .list(session.submitted.as_ref())
            .map_err(|error| error.to_string())?;
        Ok(DesktopSnapshot {
            target: self.0.target.clone(),
            local_form_port: self.0.local_form_port,
            provider: ProviderStatus {
                selected: session.provider,
                openai_configured: env::var("OPENAI_API_KEY")
                    .ok()
                    .is_some_and(|key| !key.trim().is_empty()),
            },
            current: session.current.clone(),
            workflow: session.workflow().cloned(),
            workflows: session
                .workflows
                .values()
                .rev()
                .map(|workflow| WorkflowListItem {
                    id: workflow.id.clone(),
                    display_name: workflow.display_name.clone(),
                    target: workflow.file.web.as_ref().map(|web| web.url.clone()),
                })
                .collect(),
            unresolved,
            last_replay: session.last_replay.clone(),
        })
    }

    fn emit_state(&self) {
        if let Ok(snapshot) = self.snapshot() {
            let _ = self.0.app.emit(STATE_EVENT, snapshot);
        }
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
            self.finish_submission(&mut session, false)?;
            if self.0.journal.contains(&request)? {
                return Err(io::Error::other(DUPLICATE));
            }
            let view = session
                .current
                .as_mut()
                .filter(|view| view.id == id && view.active())
                .ok_or_else(|| io::Error::other("Lượt chạy không còn hoạt động."))?;
            view.phase = Phase::Approval;
            view.model_calls = Some(model_calls);
            view.approval = Some(request);
            view.revision += 1;
            session.decision = Some(send);
        }
        self.emit_state();
        receive.await.map_err(io::Error::other)
    }

    async fn wait_for_correction(
        &self,
        id: u64,
        correction: CorrectionView,
        cancel: Arc<Notify>,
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
            self.finish_submission(&mut session, false)
                .map_err(|error| error.to_string())?;
            session.correction = Some(send);
        }
        self.emit_state();
        tokio::select! {
            () = cancel.notified() => Err("CANCELLED: người dùng đã dừng lượt chạy.".to_owned()),
            result = timeout(Duration::from_secs(120), receive) => match result {
                Ok(Ok(Some(values))) => Ok(values),
                Ok(Ok(None)) => Err("Đã dừng sửa dữ liệu.".to_owned()),
                _ => Err("Đã hết thời gian sửa dữ liệu.".to_owned()),
            },
        }
    }
}

#[derive(Deserialize)]
struct PlanInput {
    request: String,
    url: Option<String>,
    success_text: Option<String>,
    #[serde(default)]
    confirmation_mode: ConfirmationMode,
}

#[derive(Deserialize)]
struct ReplayInputArgs {
    workflow_id: Option<String>,
    values: Values,
}

#[tauri::command]
fn get_state(state: State<'_, DesktopApp>) -> Result<DesktopSnapshot, String> {
    state.snapshot()
}

#[tauri::command]
fn set_provider(state: State<'_, DesktopApp>, provider: ProviderKind) -> Result<(), String> {
    {
        let mut session = state.session();
        if session.current.as_ref().is_some_and(RunView::active) {
            return Err("Không thể đổi provider khi đang có lượt chạy.".to_owned());
        }
        session.provider = provider;
    }
    state.emit_state();
    Ok(())
}

#[tauri::command]
fn select_workflow(state: State<'_, DesktopApp>, id: String) -> Result<(), String> {
    {
        let mut session = state.session();
        if session.current.as_ref().is_some_and(RunView::active) {
            return Err("Đang có một lượt chạy. Hãy xử lý lượt đó trước.".to_owned());
        }
        if !session.workflows.contains_key(&id) {
            return Err("Không tìm thấy workflow trong thư viện.".to_owned());
        }
        if session.selected.as_deref() != Some(id.as_str()) {
            session.selected = Some(id);
            session.current = None;
            session.last_replay = None;
        }
    }
    state.emit_state();
    Ok(())
}

#[tauri::command]
fn rename_workflow(
    state: State<'_, DesktopApp>,
    id: String,
    display_name: String,
) -> Result<(), String> {
    let renamed = state
        .0
        .library
        .rename(&id, &display_name)
        .map_err(|error| error.to_string())?;
    {
        let mut session = state.session();
        if let Some(workflow) = session.workflows.get_mut(&id) {
            workflow.display_name = renamed;
        }
    }
    state.emit_state();
    Ok(())
}

#[tauri::command]
fn delete_workflow(state: State<'_, DesktopApp>, id: String) -> Result<(), String> {
    {
        let mut session = state.session();
        if session.current.as_ref().is_some_and(RunView::active) {
            return Err("Không thể xóa workflow khi đang có lượt chạy.".to_owned());
        }
        state
            .0
            .library
            .delete(&id)
            .map_err(|error| error.to_string())?;
        session.workflows.remove(&id);
        if session.selected.as_deref() == Some(id.as_str()) {
            session.selected = None;
            session.current = None;
            session.last_replay = None;
        }
    }
    state.emit_state();
    Ok(())
}

#[tauri::command]
fn export_workflow_json(state: State<'_, DesktopApp>, id: String) -> Result<String, String> {
    let path = {
        let session = state.session();
        session
            .workflows
            .get(&id)
            .map(|workflow| workflow.file.path.clone())
            .ok_or_else(|| "Không tìm thấy workflow trong thư viện.".to_owned())?
    };
    fs::read_to_string(path).map_err(|error| error.to_string())
}

#[tauri::command]
fn reconcile_submission(state: State<'_, DesktopApp>, id: String) -> Result<Submission, String> {
    let submission =
        reconcile_journal_entry(&state.0.journal, &id, None).map_err(|error| error.to_string())?;
    state.emit_state();
    Ok(submission)
}

#[tauri::command]
fn start_plan(state: State<'_, DesktopApp>, input: PlanInput) -> Result<(), String> {
    check_text(&input.request, 4_000)?;
    let (id, cancel, task) = {
        let mut session = state.session();
        if session.current.as_ref().is_some_and(RunView::active) {
            return Err("Đang có một lượt chạy. Hãy xử lý lượt đó trước.".to_owned());
        }
        let provider = session.provider;
        let task = match input
            .url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        {
            None => Task::PlanFixture {
                prompt: input.request,
                provider,
            },
            Some(raw_url) => {
                let url = form_url(raw_url, state.0.local_form_port)
                    .map_err(|error| error.to_string())?;
                let success_text =
                    confirmation_text(input.success_text.as_deref().unwrap_or_default())
                        .map_err(|error| error.to_string())?;
                Task::PlanExternal {
                    prompt: input.request,
                    provider,
                    url,
                    success_text,
                    confirmation_mode: input.confirmation_mode,
                }
            }
        };
        let (id, cancel) = begin_run(&mut session, Kind::Plan);
        (id, cancel, task)
    };
    state.emit_state();
    let app = state.inner().clone();
    tauri::async_runtime::spawn(execute(app, id, task, cancel));
    Ok(())
}

#[tauri::command]
fn start_replay(state: State<'_, DesktopApp>, input: ReplayInputArgs) -> Result<(), String> {
    let (id, cancel, task) = {
        let mut session = state.session();
        if session.current.as_ref().is_some_and(RunView::active) {
            return Err("Đang có một lượt chạy. Hãy xử lý lượt đó trước.".to_owned());
        }
        let saved = session
            .workflow()
            .ok_or_else(|| "Hãy chọn workflow trong thư viện hoặc tạo workflow mới.".to_owned())?
            .clone();
        if input
            .workflow_id
            .as_ref()
            .is_some_and(|workflow_id| workflow_id != &saved.id)
        {
            return Err(
                "Workflow đã thay đổi. Hãy kiểm tra lựa chọn trước khi chạy lại.".to_owned(),
            );
        }
        let task = if let Some(web) = &saved.file.web {
            web.bind(&input.values).map_err(str::to_owned)?;
            Task::ReplayExternal {
                values: input.values,
                path: saved.file.path,
            }
        } else {
            let requester = input
                .values
                .get("requester")
                .cloned()
                .ok_or_else(|| "Thiếu trường Tên.".to_owned())?;
            let message = input
                .values
                .get("message")
                .cloned()
                .ok_or_else(|| "Thiếu trường Nội dung.".to_owned())?;
            check_text(&requester, 100)?;
            check_text(&message, 4_000)?;
            Task::ReplayFixture {
                requester,
                message,
                path: saved.file.path,
            }
        };
        let (id, cancel) = begin_run(&mut session, Kind::Replay);
        (id, cancel, task)
    };
    state.emit_state();
    let app = state.inner().clone();
    tauri::async_runtime::spawn(execute(app, id, task, cancel));
    Ok(())
}

#[tauri::command]
fn decide_approval(
    state: State<'_, DesktopApp>,
    id: u64,
    revision: u64,
    approve: bool,
) -> Result<(), String> {
    {
        let mut session = state.session();
        let view = session
            .current
            .as_ref()
            .filter(|view| {
                view.id == id && view.revision == revision && view.phase == Phase::Approval
            })
            .ok_or_else(|| "Phiếu duyệt đã thay đổi hoặc hết hạn.".to_owned())?;
        if session
            .decision
            .as_ref()
            .is_none_or(oneshot::Sender::is_closed)
        {
            return Err("Phiếu duyệt đã hết hạn.".to_owned());
        }
        let (decision, reservation) = if approve {
            let request = view
                .approval
                .as_ref()
                .ok_or_else(|| "Phiếu duyệt đã hết hạn.".to_owned())?;
            let run_id = view
                .run_id
                .as_deref()
                .ok_or_else(|| "Lượt chạy chưa sẵn sàng.".to_owned())?;
            let reservation = state.0.journal.reserve(request, run_id).map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    DUPLICATE.to_owned()
                } else {
                    error.to_string()
                }
            })?;
            (ApprovalDecision::Approve, Some(reservation))
        } else {
            (ApprovalDecision::Reject, None)
        };
        let send = session
            .decision
            .take()
            .expect("decision checked under lock");
        session.submitted = reservation;
        if send.send(decision).is_err() {
            state
                .finish_submission(&mut session, false)
                .map_err(|error| error.to_string())?;
            return Err("Phiếu duyệt đã hết hạn.".to_owned());
        }
        let view = session
            .current
            .as_mut()
            .expect("approval checked under lock");
        view.phase = Phase::Running;
        view.approval = None;
    }
    state.emit_state();
    Ok(())
}

#[tauri::command]
fn submit_correction(
    state: State<'_, DesktopApp>,
    id: u64,
    revision: u64,
    values: Option<Values>,
) -> Result<(), String> {
    let send = {
        let mut session = state.session();
        let view = session
            .current
            .as_mut()
            .filter(|view| {
                view.id == id && view.revision == revision && view.phase == Phase::Correction
            })
            .ok_or_else(|| "Phiên sửa dữ liệu đã thay đổi hoặc hết hạn.".to_owned())?;
        if let Some(updated) = &values {
            let correction = view
                .correction
                .as_ref()
                .ok_or_else(|| "Phiên sửa dữ liệu đã hết hạn.".to_owned())?;
            correction.workflow.bind(updated).map_err(str::to_owned)?;
            if updated == &correction.values {
                return Err("Hãy sửa ít nhất một trường trước khi duyệt lại.".to_owned());
            }
        }
        view.phase = Phase::Running;
        view.correction = None;
        session
            .correction
            .take()
            .ok_or_else(|| "Phiên sửa dữ liệu đã hết hạn.".to_owned())?
    };
    send.send(values)
        .map_err(|_| "Phiên sửa dữ liệu đã hết hạn.".to_owned())?;
    state.emit_state();
    Ok(())
}

#[tauri::command]
fn cancel_run(state: State<'_, DesktopApp>) -> Result<(), String> {
    let cancel = {
        let mut session = state.session();
        if !session.current.as_ref().is_some_and(RunView::active) {
            return Err("Hiện không có lượt chạy nào đang hoạt động.".to_owned());
        }
        session.decision = None;
        session.correction = None;
        session.cancel.clone()
    };
    if let Some(notify) = cancel {
        notify.notify_waiters();
    }
    Ok(())
}

fn begin_run(session: &mut Session, kind: Kind) -> (u64, Arc<Notify>) {
    session.next_id += 1;
    let id = session.next_id;
    let cancel = Arc::new(Notify::new());
    session.cancel = Some(cancel.clone());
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
    (id, cancel)
}

fn check_text(value: &str, max_chars: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > max_chars {
        return Err(format!("Nhập từ 1 đến {max_chars} ký tự."));
    }
    Ok(())
}

async fn execute(app: DesktopApp, id: u64, task: Task, cancel: Arc<Notify>) {
    let mut run = match RunSession::open(None) {
        Ok(run) => run,
        Err(error) => {
            finish(&app, id, 0, Err(error.to_string()));
            return;
        }
    };
    {
        let mut session = app.session();
        if let Some(view) = session.current.as_mut().filter(|view| view.id == id) {
            view.run_id = Some(run.id().to_owned());
        }
    }
    app.emit_state();

    let result = match task {
        Task::PlanFixture { prompt, provider } => {
            execute_fixture(&app, id, Some((prompt, provider)), None, &mut run, cancel).await
        }
        Task::ReplayFixture {
            requester,
            message,
            path,
        } => {
            execute_fixture(
                &app,
                id,
                None,
                Some((requester, message, path)),
                &mut run,
                cancel,
            )
            .await
        }
        Task::PlanExternal {
            prompt,
            provider,
            url,
            success_text,
            confirmation_mode,
        } => {
            execute_external(
                &app,
                id,
                ExternalMode::Plan {
                    prompt,
                    provider,
                    url,
                    success_text,
                    confirmation_mode,
                },
                &mut run,
                cancel,
            )
            .await
        }
        Task::ReplayExternal { values, path } => {
            execute_external(
                &app,
                id,
                ExternalMode::Replay { values, path },
                &mut run,
                cancel,
            )
            .await
        }
    };
    finish(&app, id, run.model_calls(), result);
}

enum ExternalMode {
    Plan {
        prompt: String,
        provider: ProviderKind,
        url: Url,
        success_text: String,
        confirmation_mode: ConfirmationMode,
    },
    Replay {
        values: Values,
        path: PathBuf,
    },
}

async fn execute_fixture(
    app: &DesktopApp,
    id: u64,
    plan_input: Option<(String, ProviderKind)>,
    replay_input: Option<(String, String, PathBuf)>,
    run: &mut RunSession,
    cancel: Arc<Notify>,
) -> RunResult {
    let mut browser = BrowserSession::launch(&app.0.target, app.0.browser.clone())
        .await
        .map_err(|error| error.to_string())?;
    let outcome = async {
        let (bound, output) = match (plan_input, replay_input) {
            (Some((prompt, provider)), None) => {
                let planner =
                    ConfiguredPlanner::from_env(provider).map_err(|error| error.to_string())?;
                let path = app
                    .0
                    .library
                    .workflow_path(run.id())
                    .map_err(|error| error.to_string())?;
                let mut output =
                    WorkflowOutput::new(&path, None).map_err(|error| error.to_string())?;
                run.event(json!({ "state": "PLANNING" }))
                    .map_err(|error| error.to_string())?;
                let observation = browser
                    .observe_form(&app.0.target)
                    .await
                    .map_err(|error| error.to_string())?;
                let request = planner
                    .prepare_service_request(&prompt, &observation)
                    .map_err(|error| error.to_string())?;
                run.model_request().map_err(|error| error.to_string())?;
                let PlanResponse {
                    data: Plan { workflow, values },
                    usage,
                } = tokio::select! {
                    () = cancel.notified() => {
                        let _ = run.stopped("CANCELLED");
                        return Err("CANCELLED: người dùng đã dừng lượt chạy.".to_owned());
                    }
                    result = request.send() => result.map_err(planner_message)?,
                };
                run.record_usage(usage).map_err(|error| error.to_string())?;
                let bound = workflow.bind(values).map_err(|error| error.to_string())?;
                output.stage(&workflow).map_err(|error| error.to_string())?;
                (bound, Some(output))
            }
            (None, Some((requester, message, path))) => {
                let workflow: Workflow = serde_json::from_str(
                    &fs::read_to_string(path).map_err(|error| error.to_string())?,
                )
                .map_err(|error| error.to_string())?;
                let bound = workflow
                    .bind(BTreeMap::from([
                        ("requester".to_owned(), requester),
                        ("message".to_owned(), message),
                    ]))
                    .map_err(|error| error.to_string())?;
                (bound, None)
            }
            _ => unreachable!("fixture task is either plan or replay"),
        };
        let model_calls = run.model_calls();
        let report = run
            .execute_with_approval(
                &bound,
                &mut browser,
                ReplayOptions::default(),
                |request| app.clone().approval(id, model_calls, request),
                cancel.notified(),
                || {},
            )
            .await
            .map_err(|error| error.to_string())?;
        let file = output
            .map(|output| publish_workflow(output, &report, run))
            .transpose()?
            .map(|path| WorkflowFile { path, web: None });
        Ok((report, file))
    }
    .await;
    let _ = browser.close().await;
    outcome
}

async fn execute_external(
    app: &DesktopApp,
    id: u64,
    mode: ExternalMode,
    run: &mut RunSession,
    cancel: Arc<Notify>,
) -> RunResult {
    let (url, success_text, target, replay, plan_input) = match mode {
        ExternalMode::Plan {
            prompt,
            provider,
            url,
            success_text,
            confirmation_mode,
        } => (
            url,
            success_text,
            WebFormTarget {
                action: None,
                form_id: None,
                confirmation_mode,
            },
            None,
            Some((prompt, provider, confirmation_mode)),
        ),
        ExternalMode::Replay { values, path } => {
            let workflow: WebWorkflow =
                serde_json::from_slice(&fs::read(path).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            workflow.bind(&values).map_err(str::to_owned)?;
            let url = form_url(&workflow.url, app.0.local_form_port)
                .map_err(|error| error.to_string())?;
            let success_text =
                confirmation_text(&workflow.success_text).map_err(|error| error.to_string())?;
            let target = WebFormTarget {
                action: Some(workflow.action.clone()),
                form_id: workflow.form_id.clone(),
                confirmation_mode: workflow.confirmation_mode,
            };
            (url, success_text, target, Some((workflow, values)), None)
        }
    };
    let timestamp = run
        .id()
        .rsplit('-')
        .next()
        .ok_or("Thiếu mã lượt chạy.")?
        .to_owned();
    let open_form = || {
        WebFormSession::open_with_target(
            url.clone(),
            success_text.clone(),
            target.clone(),
            timestamp.clone(),
            app.0.browser.clone(),
        )
    };
    let mut browser = Some(open_form().await.map_err(|error| error.to_string())?);
    let outcome = async {
        let initial = browser.as_ref().expect("opened initial form");
        let (workflow, mut values, output) = match (replay, plan_input) {
            (Some((workflow, values)), None) => {
                initial
                    .require_contract(&workflow)
                    .map_err(|error| error.to_string())?;
                (workflow, values, None)
            }
            (None, Some((prompt, provider, confirmation_mode))) => {
                let workflow = WebWorkflow {
                    schema_version: 2,
                    url: url.to_string(),
                    action: initial.action().to_owned(),
                    form_id: initial.form_id().map(str::to_owned),
                    success_text: success_text.clone(),
                    confirmation_mode,
                    fields: initial.fields().to_vec(),
                };
                run.event(json!({ "state": "PLANNING" }))
                    .map_err(|error| error.to_string())?;
                let planner =
                    ConfiguredPlanner::from_env(provider).map_err(|error| error.to_string())?;
                let request = planner
                    .prepare_web_form(&prompt, &workflow.fields)
                    .map_err(|error| error.to_string())?;
                run.model_request().map_err(|error| error.to_string())?;
                let PlanResponse { data, usage } = tokio::select! {
                    () = cancel.notified() => {
                        let _ = run.stopped("CANCELLED");
                        return Err("CANCELLED: người dùng đã dừng lượt chạy.".to_owned());
                    }
                    result = request.send() => match result {
                        Ok(response) => response,
                        Err(error) => {
                            let _ = run.stopped("PLANNER_ERROR");
                            return Err(planner_message(error));
                        }
                    }
                };
                run.record_usage(usage).map_err(|error| error.to_string())?;
                let path = app
                    .0
                    .library
                    .workflow_path(run.id())
                    .map_err(|error| error.to_string())?;
                let mut output =
                    WorkflowOutput::new(&path, None).map_err(|error| error.to_string())?;
                output.stage(&workflow).map_err(|error| error.to_string())?;
                (workflow, data, Some(output))
            }
            _ => unreachable!("external task is either plan or replay"),
        };

        let report = loop {
            let input = workflow.bind(&values).map_err(str::to_owned)?;
            let model_calls = run.model_calls();
            let attempt = run
                .execute_with_approval(
                    input,
                    browser.as_mut().expect("opened form for attempt"),
                    ReplayOptions::default(),
                    |request| app.clone().approval(id, model_calls, request),
                    cancel.notified(),
                    || {},
                )
                .await;
            if let Some(form) = browser.take() {
                let _ = form.close().await;
            }
            match attempt {
                Ok(report) => break report,
                Err(ReplayError::ValidationRejected { reasons }) => {
                    values = app
                        .wait_for_correction(
                            id,
                            CorrectionView {
                                workflow: workflow.clone(),
                                values,
                                reasons,
                            },
                            cancel.clone(),
                        )
                        .await?;
                    run.event(json!({ "state": "CORRECTION_PROVIDED" }))
                        .map_err(|error| error.to_string())?;
                    browser = Some(open_form().await.map_err(|error| error.to_string())?);
                    browser
                        .as_ref()
                        .expect("reopened form")
                        .require_contract(&workflow)
                        .map_err(|error| error.to_string())?;
                }
                Err(error) => return Err(error.to_string()),
            }
        };

        let file = output
            .map(|output| publish_workflow(output, &report, run))
            .transpose()?
            .map(|path| WorkflowFile {
                path,
                web: Some(workflow),
            });
        Ok((report, file))
    }
    .await;
    if let Some(form) = browser {
        let _ = form.close().await;
    }
    outcome
}

fn finish(app: &DesktopApp, id: u64, model_calls: u8, result: RunResult) {
    {
        let mut session = app.session();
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
        if let Err(error) = app.finish_submission(&mut session, unknown) {
            eprintln!("Không cập nhật được sổ gửi: {error}");
        }
        session.decision = None;
        session.correction = None;
        session.cancel = None;
    }
    app.emit_state();
}

fn planner_message(error: PlannerError) -> String {
    match error {
        PlannerError::Unsupported => {
            "Model chưa tìm được đủ dữ liệu cho các trường bắt buộc. Hãy ghi rõ tên trường và giá trị trong yêu cầu."
                .to_owned()
        }
        PlannerError::Transport => {
            "Không kết nối được model planner. Hãy kiểm tra llama-server hoặc kết nối mạng."
                .to_owned()
        }
        other => other.to_string(),
    }
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let library = WorkflowLibrary::default_workspace();
            let workflows = library.load()?;
            let journal = Journal::open_default()?;
            let browser = BrowserOptions {
                chrome_executable: env::var_os("CHROMIUM_BIN").map(PathBuf::from),
                headed: false,
            };
            let local_form_port = env::var("AGENTIC_ALLOW_LOCAL_FORM")
                .ok()
                .and_then(|value| value.parse::<u16>().ok());

            let target = tauri::async_runtime::block_on(async {
                let fixture = Fixture::bind().await?;
                let url = format!("http://{}/", fixture.address()?);
                tauri::async_runtime::spawn(async move {
                    let _ = fixture.serve(std::future::pending()).await;
                });
                Ok::<_, io::Error>(url)
            })?;

            let desktop = DesktopApp(Arc::new(DesktopInner {
                app: handle,
                target,
                local_form_port,
                browser,
                library,
                journal,
                session: Mutex::new(Session {
                    provider: ProviderKind::Local,
                    next_id: 0,
                    current: None,
                    workflows,
                    selected: None,
                    last_replay: None,
                    decision: None,
                    correction: None,
                    cancel: None,
                    submitted: None,
                }),
            }));
            app.manage(desktop);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_provider,
            select_workflow,
            rename_workflow,
            delete_workflow,
            export_workflow_json,
            reconcile_submission,
            start_plan,
            start_replay,
            decide_approval,
            submit_correction,
            cancel_run,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Agentic Computer Desktop");
}
