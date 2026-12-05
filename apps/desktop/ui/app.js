const invoke = (cmd, args = {}) => window.__TAURI__.core.invoke(cmd, args);
const listen = (event, handler) => window.__TAURI__.event.listen(event, handler);

const $ = id => document.getElementById(id);
const state = { snapshot: null };

function showNotice(message) {
  const box = $("notice");
  if (!message) {
    box.hidden = true;
    box.textContent = "";
    return;
  }
  box.textContent = String(message);
  box.hidden = false;
}

function formatTelemetry(report) {
  if (!report) return "";
  return `${report.duration_ms ?? 0} ms · input ${report.input_tokens ?? 0} tok · output ${report.output_tokens ?? 0} tok`;
}

function buildFieldInputs(container, fields, values = {}) {
  container.innerHTML = "";
  for (const field of fields) {
    const current = Object.hasOwn(values, field.name) ? values[field.name] : "";
    if (field.kind === "checkbox") {
      const label = document.createElement("label");
      label.className = "checkbox-row";
      const input = document.createElement("input");
      input.type = "checkbox";
      input.name = field.name;
      input.checked = current === "true";
      input.required = field.required;
      label.append(input, document.createTextNode(field.label));
      container.append(label);
      continue;
    }
    const label = document.createElement("label");
    label.textContent = field.label + (field.required ? " *" : "");
    container.append(label);

    if (field.kind === "radio") {
      const group = document.createElement("div");
      group.className = "radio-group";
      for (const choice of field.choices) {
        const optionLabel = document.createElement("label");
        const radio = document.createElement("input");
        radio.type = "radio";
        radio.name = field.name;
        radio.value = choice;
        radio.checked = current === choice;
        radio.required = field.required;
        optionLabel.append(radio, document.createTextNode(choice));
        group.append(optionLabel);
      }
      container.append(group);
    } else if (field.kind === "select") {
      const select = document.createElement("select");
      select.name = field.name;
      select.required = field.required;
      for (const choice of field.choices) {
        const option = document.createElement("option");
        option.value = choice;
        option.textContent = choice;
        if (choice === current) option.selected = true;
        select.append(option);
      }
      container.append(select);
    } else if (field.kind === "textarea") {
      const textarea = document.createElement("textarea");
      textarea.name = field.name;
      textarea.required = field.required;
      textarea.value = current;
      container.append(textarea);
    } else {
      const input = document.createElement("input");
      input.type = field.kind || "text";
      input.name = field.name;
      input.required = field.required;
      input.value = current;
      container.append(input);
    }
  }
}

function collectDynamicValues(container, fields) {
  const values = {};
  for (const field of fields) {
    if (field.kind === "checkbox") {
      const box = container.querySelector(`input[type="checkbox"][name="${CSS.escape(field.name)}"]`);
      values[field.name] = box && box.checked ? "true" : "false";
    } else if (field.kind === "radio") {
      const chosen = container.querySelector(`input[type="radio"][name="${CSS.escape(field.name)}"]:checked`);
      values[field.name] = chosen ? chosen.value : "";
    } else {
      const el = container.querySelector(`[name="${CSS.escape(field.name)}"]`);
      values[field.name] = el ? el.value : "";
    }
  }
  return values;
}

function render(snapshot) {
  state.snapshot = snapshot;
  const active = snapshot.current && ["running", "approval", "correction"].includes(snapshot.current.phase);

  $("workflow-count").textContent = String(snapshot.workflows.length);
  $("provider-select").value = snapshot.provider.selected;
  $("provider-select").disabled = Boolean(active);
  $("provider-tag").textContent = snapshot.provider.selected === "openai"
    ? (snapshot.provider.openai_configured ? "OpenAI · Sẵn sàng" : "OpenAI · Thiếu OPENAI_API_KEY")
    : "Local Qwen3-4B";

  const status = $("connection-status");
  status.dataset.state = active ? "running" : "ready";
  $("connection-label").textContent = active ? "Đang xử lý" : "Sẵn sàng (IPC)";

  const select = $("workflow-library");
  const selectedId = snapshot.workflow ? snapshot.workflow.id : "";
  select.innerHTML = '<option value="">Chọn workflow</option>';
  for (const item of snapshot.workflows) {
    const option = document.createElement("option");
    option.value = item.id;
    const title = item.display_name ? `${item.display_name} (${item.id})` : item.id;
    option.textContent = item.target ? `${title} — ${item.target}` : title;
    if (item.id === selectedId) option.selected = true;
    select.append(option);
  }
  select.disabled = Boolean(active) || snapshot.workflows.length === 0;
  $("rename-workflow").disabled = Boolean(active) || !selectedId;
  $("delete-workflow").disabled = Boolean(active) || !selectedId;
  $("plan-button").disabled = Boolean(active);
  $("export-workflow").hidden = !selectedId;

  const wf = snapshot.workflow;
  $("replay-fields").disabled = Boolean(active) || !wf;
  $("workflow-version").textContent = wf && wf.web ? "JSON v2" : "JSON v1";
  if (wf && wf.web) {
    $("replay-target").hidden = false;
    $("replay-target").textContent = `Đích: ${wf.web.url}`;
    $("fixture-fields").hidden = true;
    $("external-fields").hidden = false;
    if ($("external-fields").dataset.wfId !== wf.id) {
      buildFieldInputs($("external-fields"), wf.web.fields);
      $("external-fields").dataset.wfId = wf.id;
    }
    $("replay-hint").textContent = "Điền giá trị mới rồi bấm Chạy lại workflow (0 lần gọi model).";
  } else {
    $("replay-target").hidden = true;
    $("fixture-fields").hidden = false;
    $("external-fields").hidden = true;
    $("external-fields").dataset.wfId = "";
    $("replay-hint").textContent = wf
      ? "Sẵn sàng chạy lại trên form mẫu tích hợp (0 lần gọi model)."
      : "Có thể chạy lại sau khi lưu workflow đầu tiên.";
  }

  const activity = $("activity");
  const cur = snapshot.current;
  if (!cur) {
    activity.hidden = true;
  } else {
    activity.hidden = false;
    activity.dataset.phase = cur.phase;
    activity.classList.toggle("awaiting", cur.phase === "approval" || cur.phase === "correction");
    const phaseLabels = {
      running: "Đang chạy",
      approval: "Chờ duyệt gửi",
      correction: "Cần sửa dữ liệu",
      verified: "Đã xác minh",
      stopped: "Đã dừng"
    };
    $("phase").textContent = phaseLabels[cur.phase] || cur.phase;
    $("stop-run").hidden = !active;
    $("run-status").textContent = cur.error || (cur.report ? `Biên nhận ${cur.report.receipt_id} (${formatTelemetry(cur.report)})` : "Đang thực thi...");

    const approvalBox = $("approval");
    if (cur.phase === "approval" && cur.approval) {
      approvalBox.hidden = false;
      $("approval-destination").textContent = cur.approval.destination;
      const fields = cur.approval.fields || [];
      if (fields.length > 0) {
        $("approval-legacy").hidden = true;
        $("approval-fields").hidden = false;
        $("approval-fields").innerHTML = "";
        $("approval-hidden-fields").innerHTML = "";
        let hasHidden = false;
        for (const f of fields) {
          const item = document.createElement("div");
          const dt = document.createElement("dt");
          dt.textContent = f.label || f.name;
          const dd = document.createElement("dd");
          dd.textContent = f.value;
          item.append(dt, dd);
          if (f.hidden) {
            hasHidden = true;
            $("approval-hidden-fields").append(item);
          } else {
            $("approval-fields").append(item);
          }
        }
        $("approval-technical").hidden = !hasHidden;
      } else {
        $("approval-legacy").hidden = false;
        $("approval-fields").hidden = true;
        $("approval-technical").hidden = true;
        $("approval-name").textContent = cur.approval.name;
        $("approval-description").textContent = cur.approval.description;
      }
    } else {
      approvalBox.hidden = true;
    }

    const corrForm = $("correction-form");
    if (cur.phase === "correction" && cur.correction) {
      corrForm.hidden = false;
      const list = $("correction-reasons");
      list.innerHTML = "";
      for (const reason of cur.correction.reasons) {
        const li = document.createElement("li");
        li.textContent = reason;
        list.append(li);
      }
      if (corrForm.dataset.revision !== String(cur.revision)) {
        buildFieldInputs($("correction-inputs"), cur.correction.workflow.fields, cur.correction.values);
        corrForm.dataset.revision = String(cur.revision);
      }
    } else {
      corrForm.hidden = true;
      corrForm.dataset.revision = "";
    }
  }

  $("plan-receipt").textContent = wf && wf.report ? wf.report.receipt_id : "Chưa có biên nhận";
  $("plan-calls").textContent = wf && wf.report ? String(wf.report.model_calls) : "—";
  $("plan-telemetry").textContent = cur && cur.kind === "plan" && cur.report ? formatTelemetry(cur.report) : "";

  const lr = snapshot.last_replay;
  $("replay-receipt").textContent = lr ? lr.receipt_id : "Chưa có biên nhận";
  $("replay-calls").textContent = lr ? String(lr.model_calls) : "—";
  $("replay-telemetry").textContent = lr ? formatTelemetry(lr) : "";

  const unresolvedBox = $("unresolved");
  const unresolvedList = $("unresolved-list");
  unresolvedList.innerHTML = "";
  if (snapshot.unresolved.length > 0) {
    unresolvedBox.hidden = false;
    for (const item of snapshot.unresolved) {
      const li = document.createElement("li");
      const info = document.createElement("span");
      info.textContent = `[${item.status}] ${item.origin} · run ${item.run_id}`;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "secondary compact";
      btn.textContent = "Đã kiểm tra — Gỡ chặn";
      btn.addEventListener("click", async () => {
        if (!window.confirm(`Xác nhận bạn đã kiểm tra kết quả trên ${item.origin} và muốn gỡ chặn lượt gửi này?`)) {
          return;
        }
        try {
          showNotice("");
          await invoke("reconcile_submission", { id: item.id });
        } catch (err) {
          showNotice(err);
        }
      });
      li.append(info, btn);
      unresolvedList.append(li);
    }
  } else {
    unresolvedBox.hidden = true;
  }
}

$("form-url").addEventListener("input", () => {
  const hasUrl = $("form-url").value.trim().length > 0;
  $("url-confirmation").hidden = !hasUrl;
  $("success-text").required = hasUrl;
});

$("provider-select").addEventListener("change", async () => {
  try {
    showNotice("");
    await invoke("set_provider", { provider: $("provider-select").value });
  } catch (err) {
    showNotice(err);
  }
});

$("workflow-library").addEventListener("change", async () => {
  const id = $("workflow-library").value;
  if (!id) return;
  try {
    showNotice("");
    await invoke("select_workflow", { id });
  } catch (err) {
    showNotice(err);
  }
});

$("rename-workflow").addEventListener("click", async () => {
  const wf = state.snapshot?.workflow;
  if (!wf) return;
  const next = window.prompt("Nhập tên hiển thị mới cho workflow (để trống để bỏ tên):", wf.display_name || "");
  if (next === null) return;
  try {
    showNotice("");
    await invoke("rename_workflow", { id: wf.id, displayName: next });
  } catch (err) {
    showNotice(err);
  }
});

$("delete-workflow").addEventListener("click", async () => {
  const wf = state.snapshot?.workflow;
  if (!wf) return;
  if (!window.confirm(`Xóa vĩnh viễn workflow "${wf.display_name || wf.id}" khỏi máy?`)) return;
  try {
    showNotice("");
    await invoke("delete_workflow", { id: wf.id });
  } catch (err) {
    showNotice(err);
  }
});

$("export-workflow").addEventListener("click", async () => {
  const wf = state.snapshot?.workflow;
  if (!wf) return;
  try {
    showNotice("");
    const jsonText = await invoke("export_workflow_json", { id: wf.id });
    const blob = new Blob([jsonText], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${wf.id}.workflow.json`;
    a.click();
    URL.revokeObjectURL(url);
  } catch (err) {
    showNotice(err);
  }
});

$("plan-form").addEventListener("submit", async event => {
  event.preventDefault();
  try {
    showNotice("");
    await invoke("start_plan", {
      input: {
        request: $("prompt").value,
        url: $("form-url").value.trim() || null,
        success_text: $("success-text").value.trim() || null,
        confirmation_mode: $("confirmation-mode").value
      }
    });
  } catch (err) {
    showNotice(err);
  }
});

$("replay-form").addEventListener("submit", async event => {
  event.preventDefault();
  const wf = state.snapshot?.workflow;
  if (!wf) return;
  const values = wf.web
    ? collectDynamicValues($("external-fields"), wf.web.fields)
    : { requester: $("requester").value, message: $("message").value };
  try {
    showNotice("");
    await invoke("start_replay", {
      input: { workflow_id: wf.id, values }
    });
  } catch (err) {
    showNotice(err);
  }
});

$("approve").addEventListener("click", async () => {
  const cur = state.snapshot?.current;
  if (!cur) return;
  try {
    showNotice("");
    await invoke("decide_approval", { id: cur.id, revision: cur.revision, approve: true });
  } catch (err) {
    showNotice(err);
  }
});

$("reject").addEventListener("click", async () => {
  const cur = state.snapshot?.current;
  if (!cur) return;
  try {
    showNotice("");
    await invoke("decide_approval", { id: cur.id, revision: cur.revision, approve: false });
  } catch (err) {
    showNotice(err);
  }
});

$("correction-form").addEventListener("submit", async event => {
  event.preventDefault();
  const cur = state.snapshot?.current;
  if (!cur || !cur.correction) return;
  const values = collectDynamicValues($("correction-inputs"), cur.correction.workflow.fields);
  try {
    showNotice("");
    await invoke("submit_correction", { id: cur.id, revision: cur.revision, values });
  } catch (err) {
    showNotice(err);
  }
});

$("cancel-correction").addEventListener("click", async () => {
  const cur = state.snapshot?.current;
  if (!cur) return;
  try {
    showNotice("");
    await invoke("submit_correction", { id: cur.id, revision: cur.revision, values: null });
  } catch (err) {
    showNotice(err);
  }
});

$("stop-run").addEventListener("click", async () => {
  try {
    showNotice("");
    await invoke("cancel_run");
  } catch (err) {
    showNotice(err);
  }
});

(async () => {
  try {
    await listen("desktop:state", event => render(event.payload));
    const snapshot = await invoke("get_state");
    render(snapshot);
  } catch (err) {
    showNotice(`Không khởi tạo được giao tiếp Desktop IPC: ${err}`);
  }
})();
