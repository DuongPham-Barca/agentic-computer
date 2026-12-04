async function checkForDescriptionChange() {
  const response = await fetch("/_fixture/description", { cache: "no-store" });
  const description = await response.json();
  if (description === null) {
    setTimeout(checkForDescriptionChange, 50);
    return;
  }

  document.querySelector("#description").value = description;
  await fetch("/_fixture/description-applied", { method: "POST" });
}
checkForDescriptionChange();
