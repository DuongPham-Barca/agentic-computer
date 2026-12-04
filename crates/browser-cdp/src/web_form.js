function inspectWebForm(mode, html, url, input, successText) {
  const document = new DOMParser().parseFromString(html, "text/html");
  const clean = value => value.replace(/\s+/g, " ").trim();
  const confirmed = () => [...document.querySelectorAll("h1,h2,h3,p,div,span,section,article,strong,li,output")]
    .some(node => !node.closest("form,template,script,style,textarea,[hidden],[aria-hidden=true]") &&
      clean(node.textContent) === successText);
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

  const forms = [...document.forms].filter(form => form.method === "post");
  if (forms.length !== 1) throw new Error("Trang phải có đúng một biểu mẫu POST.");
  const form = forms[0];
  const base = document.querySelector("base[href]");
  const action = new URL(form.getAttribute("action") || url, base ? new URL(base.getAttribute("href"), url) : url);
  if (form.enctype !== "application/x-www-form-urlencoded" ||
      !["", "_self"].includes(form.target) ||
      action.origin !== new URL(url).origin ||
      action.username || action.password || action.hash) {
    throw new Error("Chỉ hỗ trợ form HTML POST về cùng origin.");
  }
  const supported = new Set(["text", "email", "tel", "url", "number", "date", "textarea", "select"]);
  const fields = [];
  const labels = new Map();
  const keys = new Set();
  const technical = new Set();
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
    if (!name || !/^[A-Za-z0-9_.\[\]-]{1,100}$/.test(name) || keys.has(name)) {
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
  if (!fields.length || fields.length > 12 || keys.size > 36) {
    throw new Error("Biểu mẫu cần có từ 1 đến 12 trường nhập liệu.");
  }
  fields.sort((left, right) => left.name < right.name ? -1 : left.name > right.name ? 1 : 0);
  if (mode === "inspect") {
    return { action: action.href, fields, existing_confirmation: confirmed() };
  }
  return [...new FormData(form)].map(([name, value]) => ({
    name, label: labels.get(name) || name, value: value.replace(/\r\n?|\n/g, "\r\n"), hidden: technical.has(name)
  }));
}
