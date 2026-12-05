function inspectWebForm(mode, html, url, input, successText, options) {
  const opts = options || {};
  const matchMode = opts.match_mode === "contains" ? "contains" : "exact";
  const document = new DOMParser().parseFromString(html, "text/html");
  const clean = value => value.replace(/\s+/g, " ").trim();
  const confirmed = () => [...document.querySelectorAll("h1,h2,h3,p,div,span,section,article,strong,li,output")]
    .some(node => {
      if (node.closest("form,template,script,style,textarea,[hidden],[aria-hidden=true]")) {
        return false;
      }
      const text = clean(node.textContent);
      return matchMode === "contains" ? text.includes(successText) : text === successText;
    });
  if (mode === "receipt") {
    const messages = [...document.querySelectorAll(
      '[data-type="error-message-value"],[data-validation-error],.field-validation-error'
    )];
    for (const field of document.querySelectorAll('[aria-invalid="true"][aria-errormessage]')) {
      for (const id of field.getAttribute("aria-errormessage").split(/\s+/)) {
        const node = document.getElementById(id);
        if (node) messages.push(node);
      }
    }
    const reasons = messages
      .filter(node => !node.closest("template,script,style,textarea,[hidden],[aria-hidden=true]") &&
        node.style.display !== "none" && node.style.visibility !== "hidden")
      .map(node => clean(node.textContent).slice(0, 240)).filter(Boolean);
    return { confirmed: confirmed(), reasons: [...new Set(reasons)].slice(0, 8) };
  }

  const pageOrigin = new URL(url).origin;
  const base = document.querySelector("base[href]");
  const baseUrl = base ? new URL(base.getAttribute("href"), url) : url;
  const resolveAction = form => new URL(form.getAttribute("action") || url, baseUrl);
  const supported = new Set([
    "text", "email", "tel", "url", "number", "date", "textarea", "select", "checkbox", "radio"
  ]);

  const formInfo = form => {
    const action = resolveAction(form);
    const id = form.id ? form.id.trim() : "";
    const validTarget = form.enctype === "application/x-www-form-urlencoded" &&
      ["", "_self"].includes(form.target) &&
      action.origin === pageOrigin &&
      !action.username && !action.password && !action.hash;
    const hasEditable = [...form.elements].some(element => {
      const tag = element.localName;
      if (element.matches(":disabled") || tag === "fieldset" || tag === "output") return false;
      const kind = tag === "input" ? element.type : tag;
      return supported.has(kind) && Boolean(element.name) &&
        !element.closest("[hidden],[aria-hidden=true]");
    });
    return { form, action, id: id || null, validTarget, hasEditable };
  };

  const postForms = [...document.forms]
    .filter(form => form.method === "post")
    .map(formInfo);

  if (!postForms.length) {
    throw new Error("Trang phải có ít nhất một biểu mẫu POST.");
  }

  let selected = null;
  if (opts.target_action || opts.target_form_id) {
    const matches = postForms.filter(candidate =>
      (!opts.target_action || candidate.action.href === opts.target_action) &&
      (!opts.target_form_id || candidate.id === opts.target_form_id)
    );
    if (matches.length !== 1) {
      throw new Error("Biểu mẫu mục tiêu không tồn tại hoặc bị trùng trên trang.");
    }
    selected = matches[0];
  } else if (postForms.length === 1) {
    selected = postForms[0];
  } else {
    const candidates = postForms.filter(candidate => candidate.validTarget && candidate.hasEditable);
    if (candidates.length !== 1) {
      throw new Error("Trang có nhiều biểu mẫu POST; cần chỉ định đích action hoặc id của biểu mẫu.");
    }
    selected = candidates[0];
  }

  const { form, action, id: formId, validTarget } = selected;
  if (!validTarget) {
    throw new Error("Chỉ hỗ trợ form HTML POST về cùng origin.");
  }

  const fields = [];
  const labels = new Map();
  const keys = new Set();
  const technical = new Set();
  const radioGroups = new Map();

  for (const element of form.elements) {
    const tag = element.localName;
    if (element.matches(":disabled") || tag === "fieldset" || tag === "output") continue;
    const kind = tag === "input" ? element.type : tag;
    if (tag === "button" || ["submit", "button", "reset"].includes(kind)) {
      if (element.type === "submit" && (element.name || [...element.attributes].some(attribute => attribute.name.startsWith("form") && attribute.name !== "form"))) {
        throw new Error("Form có nút gửi riêng cần cấu hình bổ sung.");
      }
      continue;
    }
    const name = element.name;
    if (!name && kind === "hidden") continue;
    if (!name || !/^[A-Za-z0-9_.\[\]-]{1,100}$/.test(name)) {
      throw new Error("Tên trường bị thiếu, trùng hoặc không được hỗ trợ.");
    }
    if (kind === "radio") {
      if (element.readOnly || element.closest("[hidden],[aria-hidden=true]")) {
        throw new Error("Form có trường không được hỗ trợ: " + name);
      }
      if (keys.has(name) && !radioGroups.has(name)) {
        throw new Error("Tên trường bị thiếu, trùng hoặc không được hỗ trợ.");
      }
      keys.add(name);
      const value = element.value;
      if (!value || value.length > 120) {
        throw new Error("Danh sách lựa chọn không được hỗ trợ.");
      }
      let group = radioGroups.get(name);
      if (!group) {
        const legend = element.closest("fieldset")?.querySelector("legend")?.textContent || "";
        const label = clean(legend || element.getAttribute("aria-label") || name).slice(0, 120);
        group = { name, label, required: false, choices: [], elements: [] };
        radioGroups.set(name, group);
        labels.set(name, label);
      }
      if (group.choices.includes(value) || group.choices.length >= 256) {
        throw new Error("Danh sách lựa chọn không được hỗ trợ.");
      }
      group.required = group.required || element.required;
      group.choices.push(value);
      group.elements.push(element);
      continue;
    }

    if (keys.has(name)) {
      throw new Error("Tên trường bị thiếu, trùng hoặc không được hỗ trợ.");
    }
    keys.add(name);
    if (kind === "hidden") {
      if (element.value.length > 16384 || name === "_charset_") throw new Error("Trường kỹ thuật không hợp lệ.");
      technical.add(name);
      continue;
    }
    if (!supported.has(kind) || element.multiple || element.readOnly ||
        element.closest("[hidden],[aria-hidden=true]")) {
      throw new Error("Form có trường không được hỗ trợ: " + name);
    }
    const label = clean(Array.from(element.labels || [], item => item.textContent).join(" ") ||
      element.getAttribute("aria-label") || name).slice(0, 120);
    const choices = kind === "select" ? [...element.options]
      .filter(option => !option.disabled && !option.closest("optgroup[disabled]"))
      .map(option => option.value) : [];
    if (choices.length > 256 || choices.some(value => value.length > 120) ||
        new Set(choices).size !== choices.length || (kind === "select" && !choices.length)) {
      throw new Error("Danh sách lựa chọn không được hỗ trợ.");
    }
    fields.push({ name, label, kind, required: element.required, choices });
    labels.set(name, label);
    if (mode === "payload") {
      const value = Object.hasOwn(input, name) ? input[name] : undefined;
      if (kind === "checkbox") {
        if (value !== "true" && value !== "false") {
          throw new Error("Dữ liệu không hợp lệ cho trường " + label);
        }
        element.checked = value === "true";
        if (!element.checkValidity()) {
          throw new Error("Dữ liệu không hợp lệ cho trường " + label);
        }
        continue;
      }
      if (typeof value !== "string" || (kind === "select" && !choices.includes(value))) {
        throw new Error("Dữ liệu không hợp lệ cho trường " + label);
      }
      element.value = value;
      if (element.value !== value.replace(/\r\n?/g, "\n") ||
          (element.maxLength >= 0 && value.length > element.maxLength) || !element.checkValidity()) {
        throw new Error("Dữ liệu không hợp lệ cho trường " + label);
      }
    }
  }

  for (const group of radioGroups.values()) {
    fields.push({
      name: group.name,
      label: group.label,
      kind: "radio",
      required: group.required,
      choices: group.choices
    });
    if (mode === "payload") {
      const value = Object.hasOwn(input, group.name) ? input[group.name] : undefined;
      if (typeof value !== "string") {
        throw new Error("Dữ liệu không hợp lệ cho trường " + group.label);
      }
      for (const radio of group.elements) {
        radio.checked = false;
      }
      if (value !== "") {
        const chosen = group.elements.find(radio => radio.value === value);
        if (!chosen) {
          throw new Error("Dữ liệu không hợp lệ cho trường " + group.label);
        }
        chosen.checked = true;
      }
      if (group.elements.some(radio => !radio.checkValidity())) {
        throw new Error("Dữ liệu không hợp lệ cho trường " + group.label);
      }
    }
  }

  if (!fields.length || fields.length > 20 || keys.size > 48) {
    throw new Error("Biểu mẫu cần có từ 1 đến 20 trường nhập liệu.");
  }
  fields.sort((left, right) => left.name < right.name ? -1 : left.name > right.name ? 1 : 0);
  if (mode === "inspect") {
    return { action: action.href, form_id: formId, fields, existing_confirmation: confirmed() };
  }
  return [...new FormData(form)].map(([name, value]) => ({
    name, label: labels.get(name) || name, value: value.replace(/\r\n?|\n/g, "\r\n"), hidden: technical.has(name)
  }));
}
