const byId = (id) => document.getElementById(id);
const planForm = byId("plan-form");
const replayForm = byId("replay-form");
let snapshot;
let polling;
let pendingAction = false;
let replayPath;
let approvalKey;
let correctionKey;
let libraryKey;
let unresolvedKey;

function notice(message = "") {
  byId("notice").textContent = message;
  byId("notice").hidden = !message;
}

function render() {
  const run = snapshot?.current;
  const saved = snapshot?.workflow;
  const active = ['running', 'approval', 'correction'].includes(run?.phase);
  const approval = run?.approval;
  byId("plan-button").disabled = !snapshot || active || pendingAction;
  byId("workflow-library").disabled = !snapshot?.workflows?.length || active || pendingAction;
  byId("replay-fields").disabled = !saved || active || pendingAction;
  byId("replay-hint").hidden = Boolean(saved);
  byId("replay-hint").textContent = snapshot?.workflows?.length ? "Chọn workflow đã lưu để chạy lại." : "Có thể chạy lại sau khi lưu workflow đầu tiên.";
  byId("download").hidden = !saved;
  byId("approve").disabled = pendingAction;
  byId("reject").disabled = pendingAction;
  byId("activity").hidden = !run;
  byId("activity").classList.toggle("awaiting", Boolean(approval));
  byId("activity").dataset.phase = run?.phase ?? "idle";
  byId("approval").hidden = !approval;
  renderProgress(run);
  renderCorrection(run);

  if (snapshot) {
    byId("fixture").href = snapshot.target;
    byId("fixture").hidden = false;
  }

  renderLibrary(snapshot?.workflows ?? [], saved?.id);
  renderUnresolved(snapshot?.unresolved ?? []);
  renderReplay(saved);
  showResult("plan", saved?.report);
  showResult("replay", snapshot?.last_replay);
  if (!run) return;

  const phases = {
    running: "Đang chạy",
    approval: "Chờ duyệt",
    correction: "Cần sửa dữ liệu",
    verified: "Đã xác minh",
    stopped: "Đã dừng",
  };
  byId("phase").textContent = phases[run.phase];

  let message;
  if (approval) {
    message = run.revision > 1 ? "Nội dung đã đổi. Hãy kiểm tra và duyệt lại." : "Kiểm tra thông tin trước khi gửi.";
    byId("approval-name").textContent = approval.name;
    byId("approval-description").textContent = approval.description;
    byId("approval-destination").textContent = approval.destination;
    const key = run.id + ':' + run.revision;
    if (approvalKey !== key) {
      approvalFields(approval);
      approvalKey = key;
    }
  } else if (run.correction) {
    message = "Website từ chối dữ liệu. Hãy sửa và kiểm tra lại trước khi gửi.";
  } else if (run.report) {
    message = run.kind === "plan" ? "Đã xác minh biên nhận và lưu workflow." : "Đã xác minh biên nhận khi chạy lại workflow.";
  } else if (run.error) {
    message = describeError(run.error);
  } else {
    message = run.kind === "plan" && run.revision === 0 ? "Đang xử lý yêu cầu bằng Qwen local…" : "Đang xử lý biểu mẫu…";
  }
  if (run.model_calls !== null) message += " Số lần gọi model: " + run.model_calls + ".";
  if (byId("run-status").textContent !== message) byId("run-status").textContent = message;
}


function renderProgress(run) {
  const steps = byId("run-progress").querySelectorAll(".progress-step");
  const phase = run?.phase;
  const completed = phase === "verified" ? 3
    : ["approval", "correction"].includes(phase) ? 1
    : phase === "running" && run.revision > 0 ? 2
    : phase === "stopped" && run.revision > 0 ? 1 : 0;
  const current = phase === "running" ? (run.revision > 0 ? 2 : 0)
    : ["approval", "correction"].includes(phase) ? 1 : -1;
  steps.forEach((step, index) => {
    step.classList.toggle("is-done", index < completed);
    step.classList.toggle("is-current", index === current);
  });
}

function connection(state, label) {
  byId("connection-status").dataset.state = state;
  byId("connection-label").textContent = label;
}

function runDate(id) {
  const timestamp = id.split("-").at(-1);
  if (!/^\d{16,}$/.test(timestamp)) return id;
  const date = new Date(Number(BigInt(timestamp) / 1000000n));
  return Number.isNaN(date.getTime()) ? id : date.toLocaleString("vi-VN");
}

function renderLibrary(workflows, selected) {
  const select = byId("workflow-library");
  const key = workflows.map(workflow => workflow.id).join("|");
  if (libraryKey !== key) {
    libraryKey = key;
    const rows = workflows.map(workflow => {
      const option = document.createElement("option");
      option.value = workflow.id;
      option.textContent = (workflow.target || "Form mẫu") + " · " + runDate(workflow.id);
      return option;
    });
    const placeholder = document.createElement("option");
    placeholder.value = "";
    placeholder.textContent = "Chọn workflow";
    placeholder.disabled = true;
    select.replaceChildren(placeholder, ...rows);
  }
  select.value = selected ?? "";
}

function renderUnresolved(records) {
  const list = byId("unresolved-list");
  byId("unresolved").hidden = records.length === 0;
  const key = records.map(record => record.run_id + "/" + record.status).join("|");
  if (unresolvedKey === key) return;
  unresolvedKey = key;
  list.replaceChildren(...records.map(record => {
    const item = document.createElement("li");
    const status = record.status === "OUTCOME_UNKNOWN" ? "OUTCOME_UNKNOWN" : "Chưa có kết quả xác minh";
    item.textContent = status + " · " + record.origin + " · " + runDate(record.run_id) + " · " + record.run_id;
    return item;
  }));
}

function renderReplay(saved) {
  if (replayPath === saved?.path) return;
  replayPath = saved?.path;
  const web = saved?.web;
  const targets = byId("external-fields");
  const old = byId("fixture-fields");
  targets.hidden = !web;
  old.hidden = Boolean(web);
  for (const control of old.querySelectorAll("input,textarea")) control.disabled = Boolean(web);
  byId("workflow-version").textContent = web ? "JSON v2" : "JSON v1";
  byId("replay-target").textContent = web?.url ?? "";
  byId("replay-target").hidden = !web;
  renderFields(targets, web?.fields ?? [], "web-parameter");
}

function renderCorrection(run) {
  const correction = run?.correction;
  byId("correction-form").hidden = !correction;
  byId("correction-fields").disabled = pendingAction;
  if (!correction) return;
  const key = run.id + ':' + run.revision;
  if (key === correctionKey) return;
  correctionKey = key;
  const reasons = correction.reasons.map(reason => {
    const item = document.createElement("li");
    item.textContent = reason;
    return item;
  });
  byId("correction-reasons").replaceChildren(...reasons);
  renderFields(byId("correction-inputs"), correction.workflow.fields, "correction-value", correction.values);
}

function renderFields(targets, fields, prefix, values) {
  targets.replaceChildren();
  for (const [index, field] of fields.entries()) {
    const label = document.createElement("label");
    const control = document.createElement(field.kind === "textarea" ? "textarea" : field.kind === "select" ? "select" : "input");
    control.id = prefix + "-" + index;
    control.name = field.name;
    control.required = field.required;
    label.htmlFor = control.id;
    label.textContent = field.label || field.name;
    if (control instanceof HTMLInputElement) control.type = field.kind;
    if (control instanceof HTMLTextAreaElement) control.rows = 2;
    if (control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement) control.maxLength = 4000;
    for (const choice of field.choices ?? []) {
      const option = document.createElement("option");
      option.value = choice;
      option.textContent = choice || "Chọn một giá trị";
      control.append(option);
    }
    if (values) control.value = values[field.name] ?? "";
    targets.append(label, control);
  }
}

function approvalFields(approval) {
  const list = approval.fields ?? [];
  byId("approval-legacy").hidden = list.length > 0;
  byId("approval-fields").hidden = !list.length;
  const visible = [];
  const technical = [];
  for (const field of list) {
    const item = document.createElement("div");
    const label = document.createElement("dt");
    const value = document.createElement("dd");
    label.textContent = field.label;
    value.textContent = field.value || "(để trống)";
    item.append(label, value);
    (field.hidden ? technical : visible).push(item);
  }
  byId("approval-fields").replaceChildren(...visible);
  byId("approval-hidden-fields").replaceChildren(...technical);
  byId("approval-technical").hidden = technical.length === 0;
}

function showConfirmationInput() {
  const external = Boolean(byId("form-url").value.trim());
  byId("url-confirmation").hidden = !external;
  byId("success-text").required = external;
}

function describeError(error) {
  if (error.startsWith("APPROVAL_REJECTED")) return "Bạn đã từ chối gửi yêu cầu.";
  if (error.startsWith("APPROVAL_TIMEOUT")) return "Phiếu duyệt đã hết hạn.";
  if (error.startsWith("OUTCOME_UNKNOWN")) return "OUTCOME_UNKNOWN · Chưa xác minh được biên nhận. Hãy kiểm tra đích gửi trước khi chạy lại.";
  return error;
}

function showResult(kind, report) {
  byId(kind + "-receipt").textContent = report?.receipt_id ?? "Chưa có biên nhận";
  byId(kind + "-calls").textContent = report?.model_calls ?? "—";
}

async function refresh() {
  const response = await fetch("/api/state", { cache: "no-store" });
  if (!response.ok) throw new Error("Không đọc được trạng thái demo.");
  snapshot = await response.json();
  const phase = snapshot.current?.phase;
  connection(["running", "approval", "correction"].includes(phase) ? "running" : "ready",
    ["running", "approval", "correction"].includes(phase) ? "Đang xử lý" : "Sẵn sàng");
  render();
}

async function poll() {
  if (!pendingAction) {
    try {
      polling = refresh();
      await polling;
    } catch (error) {
      connection("offline", "Mất kết nối");
      notice(error.message);
    } finally {
      polling = undefined;
    }
  }
  const phase = snapshot?.current?.phase;
  window.setTimeout(poll, ['running', 'approval', 'correction'].includes(phase) ? 600 : 2000);
}

async function send(path, values) {
  if (pendingAction) return;
  pendingAction = true;
  render();
  notice();
  try {
    await polling?.catch(() => {});
    const response = await fetch(path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(values),
    });
    if (!response.ok) throw new Error(await response.text());
  } catch (error) {
    notice(error.message);
  } finally {
    try {
      await refresh();
    } catch (error) {
      connection("offline", "Mất kết nối");
      notice(error.message);
    }
    pendingAction = false;
    render();
  }
}

function handleForm(event, path) {
  event.preventDefault();
  const values = Object.fromEntries(new FormData(event.currentTarget));
  if (path === "/api/replay") {
    const workflow = snapshot?.workflow;
    if (!workflow) return;
    const workflowId = { workflow_id: workflow.id };
    send(path, workflow.web ? { ...workflowId, values } : { ...workflowId, ...values });
    return;
  }
  send(path, values);
}

function correct(values) {
  const run = snapshot?.current;
  if (run?.phase !== "correction") return;
  send("/api/correct", { id: run.id, revision: run.revision, values });
}

function decision(approve) {
  const run = snapshot?.current;
  if (run?.phase !== "approval") return;
  send("/api/decision", { id: run.id, revision: run.revision, approve });
}

byId("workflow-library").addEventListener("change", (event) => {
  const id = event.currentTarget.value;
  if (id) send("/api/workflows/select", { id });
});
byId("form-url").addEventListener("input", showConfirmationInput);
showConfirmationInput();
planForm.addEventListener("submit", (event) => handleForm(event, "/api/plan"));
replayForm.addEventListener("submit", (event) => handleForm(event, "/api/replay"));
byId("approve").addEventListener("click", () => decision(true));
byId("reject").addEventListener("click", () => decision(false));
byId("correction-form").addEventListener("submit", (event) => {
  event.preventDefault();
  correct(Object.fromEntries(new FormData(event.currentTarget)));
});
byId("cancel-correction").addEventListener("click", () => correct(null));

const heroVisual = byId("hero-visual");
if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
  heroVisual.addEventListener("pointermove", (event) => {
    if (event.pointerType !== "mouse") return;
    const rect = heroVisual.getBoundingClientRect();
    const x = (event.clientX - rect.left) / rect.width - .5;
    const y = (event.clientY - rect.top) / rect.height - .5;
    heroVisual.style.setProperty("--tilt-x", (-y * 5).toFixed(2) + "deg");
    heroVisual.style.setProperty("--tilt-y", (x * 6).toFixed(2) + "deg");
  });
  heroVisual.addEventListener("pointerleave", () => {
    heroVisual.style.setProperty("--tilt-x", "0deg");
    heroVisual.style.setProperty("--tilt-y", "0deg");
  });
}
poll();
