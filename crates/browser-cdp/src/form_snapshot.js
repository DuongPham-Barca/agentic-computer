(() => {
  const form = document.querySelectorAll("form#service-request");
  if (form.length !== 1) {
    throw new Error("Expected one service-request form");
  }
  const text = (value, limit) => (value ?? "").replace(/\s+/g, " ").trim().slice(0, limit);
  const fields = Array.from(
    form[0].querySelectorAll("input:not([type=hidden]), textarea, select")
  ).slice(0, 16);
  return {
    url: location.href,
    title: text(document.title, 160),
    form: {
      id: text(form[0].id, 128),
      fields: fields.map((field) => ({
        id: text(field.id, 128),
        name: text(field.name, 128),
        label: text(Array.from(field.labels ?? [], (label) => label.textContent).join(" "), 160),
        required: field.required,
        disabled: field.matches(":disabled")
      }))
    }
  };
})()
