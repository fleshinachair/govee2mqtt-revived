// The "My effects" page. Text from the bridge and from other people is only
// ever assigned with textContent or as a value, never as HTML.

const find = (id) => document.getElementById(id);
const message = find("message");
const look = find("look");
const add = find("add");
const text = find("text");
const light = find("light");
const scene = find("scene");
const speed = find("speed");
const AS_GOVEE_MADE_IT = 50;
let saved = [];
let scenes = [];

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

function choice(value, words) {
  const option = make("option", "", words);
  option.value = value;
  return option;
}

function saved_entry(effect) {
  const { model, name, frames, lights, has_colors } = effect;
  const controls = [];
  if (lights.length) {
    const player = make("select", "form-select form-select-sm w-auto");
    player.setAttribute("aria-label", `Light to play ${name} on`);
    player.append(...lights.map(({ id, name: label }) => choice(id, label)));
    player.hidden = lights.length < 2;
    controls.push(
      player,
      button("Play", "primary", () =>
        ask(`device/${encodeURIComponent(player.value)}/scene?name=${encodeURIComponent(name)}`)),
    );
    if (has_colors) {
      controls.push(button("Change", "secondary", async () => {
        light.value = player.value;
        await show_scenes({ name, own: true });
        choose_scene();
        find("change").scrollIntoView({ block: "center" });
      }));
    }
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
        await refresh();
        const kept = chosen_scene();
        if (light.value && !(kept && !kept.own)) {
          await show_scenes();
        }
        say(`"${name}" is deleted.`);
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
  const { effects, lights, has_account } = await ask("own-effects");
  saved = effects;
  find("no-light").hidden = lights.length > 0;
  find("change").hidden = lights.length === 0;
  const chosen = light.value;
  light.replaceChildren(
    choice("", "Choose a light"),
    ...lights.map(({ id, name, model }) => choice(id, `${name} (${model})`)),
  );
  light.value = lights.some(({ id }) => id === chosen) ? chosen : "";
  find("saved").replaceChildren(...effects.map(saved_entry));
  find("none").hidden = effects.length > 0;
  find("no-account").hidden = has_account;
  look.disabled = !has_account;
}

// Lists what can be changed on the chosen light. `wanted` is the one to choose.
async function show_scenes(wanted) {
  const id = light.value;
  scenes = [];
  scene.replaceChildren();
  scene.disabled = true;
  find("version").hidden = true;
  find("no-scene").hidden = true;
  say("");
  if (!id) {
    return;
  }
  scene.append(choice("", "Looking..."));
  let found = [];
  try {
    found = await ask(`own-effects/scenes?device=${encodeURIComponent(id)}`);
  } catch (error) {
    if (light.value === id) {
      scene.replaceChildren();
      say(`The scenes could not be read: ${error.message}`, "danger");
    }
    return;
  }
  // Another light may have been chosen in the meantime
  if (light.value !== id) {
    return;
  }
  scenes = found;
  // By position, as one of your own can be called the same as one of Govee's
  const group = (label, is_own) => {
    const options = scenes.flatMap(({ name, own }, nth) => (own === is_own ? choice(nth, name) : []));
    const element = make("optgroup", "");
    element.label = label;
    element.append(...options);
    return options.length ? [element] : [];
  };
  scene.replaceChildren(
    choice("", scenes.length ? "Choose a scene" : ""),
    ...group("My effects", true),
    ...group("Govee's scenes", false),
  );
  const chosen = scenes.findIndex(({ name, own }) => own === wanted?.own && name === wanted?.name);
  scene.value = chosen < 0 ? "" : chosen;
  scene.disabled = scenes.length === 0;
  find("no-scene").hidden = scenes.length > 0;
}

function show_speed() {
  const percent = Number(speed.value);
  find("speed-shown").textContent = percent === AS_GOVEE_MADE_IT ? "normal" : `${percent}%`;
}

const chosen_scene = () => (scene.value === "" ? undefined : scenes[scene.value]);

function show_original() {
  const chosen = chosen_scene();
  find("version").hidden = !chosen;
  if (!chosen) {
    return;
  }
  const { colors, has_speed } = chosen;
  find("colors").replaceChildren(
    ...colors.map((color, nth) => {
      const input = make("input", "form-control form-control-color");
      input.type = "color";
      input.value = color;
      input.setAttribute("aria-label", `Color ${nth + 1} of ${colors.length}`);
      return input;
    }),
  );
  find("colors-part").hidden = colors.length === 0;
  find("speed-part").hidden = !has_speed;
  speed.value = AS_GOVEE_MADE_IT;
  show_speed();
}

function choose_scene() {
  show_original();
  const { name, own } = chosen_scene() ?? { name: "", own: true };
  find("name").value = own ? name : `My ${name}`.slice(0, 60);
}

function version() {
  const { name, own } = chosen_scene();
  return {
    device: light.value,
    scene: name,
    own,
    colors: [...find("colors").children].map((input) => input.value),
    speed: Number(speed.value),
  };
}

light.addEventListener("change", () => show_scenes());
scene.addEventListener("change", choose_scene);
speed.addEventListener("input", show_speed);
find("original").addEventListener("click", show_original);
find("try").addEventListener("click", () =>
  attempt(find("try"), () => ask("own-effects/scene/try", version())));
find("version").addEventListener("submit", (event) => {
  event.preventDefault();
  attempt(find("save"), async () => {
    const wanted = find("name").value.trim();
    const lights_of = ({ lights }) => lights.some(({ id }) => id === light.value);
    const is_there = saved.some((effect) => effect.name === wanted && lights_of(effect));
    if (is_there && !confirm(`Replace the effect "${wanted}"?`)) {
      return;
    }
    const source = chosen_scene();
    const { name, model } = await ask("own-effects/scene/save", { ...version(), name: wanted });
    await refresh();
    await show_scenes(source);
    // The colors that were chosen stay, unless they are what was just replaced
    if (source.own && source.name === name) {
      show_original();
    }
    find("version").hidden = !chosen_scene();
    say(`"${name}" is saved. It is in the effect list of your ${model} in a few seconds.`, "success");
  });
});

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
