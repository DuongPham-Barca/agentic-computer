function (operation, input, origin) {
  if (location.origin !== origin) throw new Error("Unexpected fixture origin");

  if (operation === "receipt") {
    if (location.pathname !== "/requests") return null;
    const receipt = document.querySelector("#receipt");
    if (!receipt) return null;
    return {
      receipt_id: receipt.textContent,
      request_id: document.querySelector("#request-id")?.textContent,
      name: document.querySelector("#receipt-name")?.textContent,
      description: document.querySelector("#receipt-description")?.textContent
    };
  }

  function findForm() {
    if (location.pathname !== "/") throw new Error("Unexpected fixture page");
    const forms = document.querySelectorAll("form#service-request");
    if (forms.length !== 1) throw new Error("Expected exactly one service-request form");
    return forms[0];
  }

  function snapshot(form) {
    const destination = new URL("/requests", origin).href;
    if (form.action !== destination || form.method !== "post" ||
        form.target !== "_self" || form.enctype !== "application/x-www-form-urlencoded") {
      throw new Error("Unexpected form destination or method");
    }
    const entries = Array.from(new FormData(form).entries());
    if (entries.length !== 3 || new Set(entries.map(([key]) => key)).size !== 3) {
      throw new Error("Unexpected form payload");
    }
    const { request_id, name, description } = Object.fromEntries(entries);
    if (typeof request_id !== "string" || !/^[1-9][0-9]*$/.test(request_id) ||
        typeof name !== "string" || !name.trim() || typeof description !== "string" ||
        !description.trim() || !form.checkValidity()) {
      throw new Error("Invalid form payload");
    }
    return { destination, request_id, name, description };
  }

  const pendingKey = Symbol.for("agentic-computer.approved-form");
  if (operation === "submit") {
    const previous = window[pendingKey];
    delete window[pendingKey];
    let form;
    let current;
    try {
      form = findForm();
      if (form !== previous) return false;
      current = snapshot(form);
    } catch (_) {
      return false;
    }
    if (Object.keys(current).some((key) => current[key] !== input[key])) return false;
    // Recheck and dispatch in the same browser task, after consuming the snapshot.
    HTMLFormElement.prototype.requestSubmit.call(form);
    return true;
  }

  const form = findForm();
  if (operation === "prepare") {
    const approval = snapshot(form);
    window[pendingKey] = form;
    return approval;
  }
  if (operation === "fill") {
    const fields = Array.from(form.elements).filter((field) => field.name === input.field);
    if (fields.length !== 1) throw new Error("Expected exactly one form field");
    const field = fields[0];
    const supported = input.field === "name"
      ? field instanceof HTMLInputElement && field.type === "text"
      : input.field === "description" && field instanceof HTMLTextAreaElement;
    if (!supported || field.id !== input.field || field.matches(":disabled") || field.readOnly) {
      throw new Error("Form field is unavailable");
    }
    field.value = input.value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  }
  throw new Error("Unsupported form operation");
}
