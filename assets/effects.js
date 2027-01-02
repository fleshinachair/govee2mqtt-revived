// The "My effects" page. Text from the bridge and from other people is only
// ever assigned with textContent or as a value, never as HTML.

const find = (id) => document.getElementById(id);
const message = find("message");
const look = find("look");
const add = find("add");
const text = find("text");

async function ask(path, body) {
  const response = await fetch(`../api/${path}`, body && {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const answer = await response.json();
  if (!response.ok) {
    throw new Error(answer?.msg ?? `status ${response.status}`);
  }
  return answer;
}

function say(words, kind = "info") {
  message.hidden = !words;
  message.className = `alert alert-${kind}`;
  message.textContent = words;
  if (words) {
    message.scrollIntoView({ block: "nearest" });
  }
}

function make(tag, className, words = "") {
  const element = document.createElement(tag);
  element.className = className;
  element.textContent = words;
  return element;
}

// Runs `action` with the button switched off, and shows what goes wrong
function button(words, style, action) {
  const element = make("button", `btn btn-sm btn-${style}`, words);
  element.type = "button";
  element.addEventListener("click", () => attempt(element, action));
  return element;
}

async function attempt(element, action) {
  element.disabled = true;
  say("");
  try {
    await action(element);
  } catch (error) {
    say(`That did not work: ${error.message}`, "danger");
  }
  element.disabled = false;
}

async function copy(words) {
  try {
    await navigator.clipboard.writeText(words);
    return true;
  } catch {
    // A page that is not served over HTTPS has no clipboard of its own
    const area = make("textarea", "");
    area.value = words;
    document.body.append(area);
    area.select();
    const copied = document.execCommand("copy");
    area.remove();
    return copied;
  }
}

function entry(name, details, ...controls) {
  const item = make("li", "list-group-item d-flex flex-wrap align-items-center gap-2");
  const words = make("div", "me-auto");
  words.append(name, make("div", "small text-body-secondary", details));
  item.append(words, ...controls);
  return item;
}

function saved_entry(effect) {
  const { model, name, frames, lights } = effect;
  const controls = [];
  if (lights.length) {
    const light = make("select", "form-select form-select-sm w-auto");
    light.setAttribute("aria-label", `Light to play ${name} on`);
    for (const { id, name: label } of lights) {
      const option = make("option", "", label);
      option.value = id;
      light.append(option);
    }
    light.hidden = lights.length < 2;
    controls.push(
      light,
      button("Play", "primary", () =>
        ask(`device/${encodeURIComponent(light.value)}/scene?name=${encodeURIComponent(name)}`)),
    );
  }
  controls.push(
    button("Copy", "secondary", async (element) => {
      const shared = JSON.stringify({ model, name, frames }, null, 2);
      const copied = await copy(shared);
      element.textContent = copied ? "Copied" : "Not copied";
      setTimeout(() => (element.textContent = "Copy"), 3000);
    }),
    button("Delete", "outline-danger", async () => {
      if (confirm(`Delete the effect "${name}"?`)) {
        await ask("own-effects/delete", { model, name });
        say(`"${name}" is deleted.`);
        await refresh();
      }
    }),
  );
  const where = lights.length
    ? lights.map((light) => light.name).join(", ")
    : "you have no light that can play it";
  return entry(make("div", "fw-semibold", name), `${model}: ${where}`, ...controls);
}

function found_entry(effect) {
  const { id, model, shortcuts, lights, usable, saved_as } = effect;
  const name = make("input", "form-control form-control-sm");
  name.value = saved_as ?? effect.name;
  name.maxLength = 60;
  name.autocomplete = "off";
  name.setAttribute("aria-label", "Name of the effect");
  const details = [`${model}: ${lights.join(", ")}`, `Tap-to-Run: ${shortcuts.join(", ")}`];
  if (!usable) {
    details.push("the bridge can't send it to this light");
  } else if (saved_as) {
    details.push("already saved");
  }
  const save = button("Save", "primary", async () => {
    const { name: kept } = await ask("own-effects/save", { id, name: name.value });
    say(`"${kept}" is saved. It is in the effect list of your ${model} in a few seconds.`, "success");
    await refresh();
  });
  save.hidden = !usable;
  name.disabled = !usable;
  return entry(name, details.join(" · "), save);
}

async function refresh() {
  const { effects, has_account } = await ask("own-effects");
  find("saved").replaceChildren(...effects.map(saved_entry));
  find("none").hidden = effects.length > 0;
  find("no-account").hidden = has_account;
  look.disabled = !has_account;
}

look.addEventListener("click", () =>
  attempt(look, async () => {
    look.textContent = "Looking...";
    try {
      const found = await ask("own-effects/found");
      find("found").replaceChildren(...found.map(found_entry));
      find("nothing").hidden = found.length > 0;
    } finally {
      look.textContent = "Look for effects";
    }
  }));

add.addEventListener("click", () =>
  attempt(add, async () => {
    const { name, model } = await ask("own-effects/add", { text: text.value });
    text.value = "";
    say(`"${name}" is added for your ${model}.`, "success");
    await refresh();
  }));

refresh().catch((error) => say(`The effects could not be read: ${error.message}`, "danger"));
