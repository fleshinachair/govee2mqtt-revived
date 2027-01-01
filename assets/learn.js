// The "Learn from the Govee app" page. Text from the bridge is only ever
// assigned with textContent or as a URL parameter, never as HTML.

const ISSUES = "https://github.com/fleshinachair/govee2mqtt-revived/issues/new";
const POLL_MS = 1000;
// The bridge ends a forgotten recording by itself, without the last status
const STOP_AT_SECONDS = 8;

const find = (id) => document.getElementById(id);
const devices = find("device");
const start = find("start");
const stop = find("stop");
const progress = find("progress");
const what = find("what");
const copy = find("copy");

let latest = null;
let busy = false;
let timer;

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

function say(text, kind = "info") {
  // Said again, a screen reader would read it out each second
  if (progress.textContent === text) {
    return;
  }
  progress.hidden = !text;
  progress.className = `alert alert-${kind}`;
  progress.textContent = text;
}

function unavailable(text) {
  find("unavailable").textContent = text;
  find("unavailable").hidden = false;
}

function plural(count, one, many) {
  return `${count} ${count === 1 ? one : many}`;
}

function summarize({ changed, new_shortcuts, messages }) {
  const lines = [];
  if (!messages.length) {
    lines.push("The device reported nothing. It may be offline.");
  } else if (!changed) {
    lines.push("The device reported only once, so there is nothing to compare.");
  } else {
    const count = Object.keys(changed.state).length + changed.frames_new.length;
    lines.push(
      count
        ? `After your change, ${plural(count, "thing was", "things were")} different in what the device reports.`
        : "The device reported no difference. A Tap-to-Run may still show the command.",
    );
  }
  if (!new_shortcuts) {
    lines.push("Your Tap-to-Run shortcuts could not be read.");
  } else if (new_shortcuts.length) {
    lines.push(`${plural(new_shortcuts.length, "new Tap-to-Run has", "new Tap-to-Runs have")} a command for it.`);
  } else {
    lines.push("There is no new Tap-to-Run for it.");
  }
  return lines;
}

function share() {
  const { report } = latest;
  const change = what.value.trim();
  find("recording").textContent = [
    `What I changed in the Govee app: ${change || "(please fill in)"}`,
    "",
    "```json",
    JSON.stringify(report, null, 2),
    "```",
  ].join("\n");

  const url = new URL(ISSUES);
  url.searchParams.set("template", "report.yml");
  url.searchParams.set("version", report.version);
  url.searchParams.set("sku", report.model);
  url.searchParams.set("title", `${report.model}: ${change}`);
  find("issue").href = url.toString();
}

function show(recording) {
  latest = recording;
  const running = Boolean(recording?.running);
  start.disabled = busy || running;
  devices.disabled = busy || running;
  stop.disabled = busy || !running || !(recording.ready || recording.silent);
  find("result").hidden = busy || running || !recording;
  clearTimeout(timer);

  if (busy) {
    return;
  }
  if (running) {
    devices.value = recording.device;
    if (recording.ready) {
      say("Recording. Now change one thing in the Govee app, then press Stop.");
    } else if (recording.silent) {
      say("The device does not answer, so there will be nothing to compare. A new Tap-to-Run may still show the command.");
    } else {
      say("Waiting for the device to say how it is now. Don't change anything yet.");
    }
    timer = setTimeout(poll, POLL_MS);
  } else {
    say("");
    if (recording) {
      find("summary").replaceChildren(
        ...summarize(recording.report).map((line) => {
          const item = document.createElement("li");
          item.textContent = line;
          return item;
        }),
      );
      share();
    }
  }
}

async function run(message, path, body) {
  busy = true;
  show(latest);
  say(message);
  let failed;
  let recording = latest;
  try {
    recording = await ask(path, body);
  } catch (error) {
    failed = error.message;
  }
  busy = false;
  show(recording);
  if (failed) {
    say(`That did not work: ${failed}`, "danger");
  }
}

async function poll() {
  try {
    const recording = await ask("recording");
    if (busy) {
      return;
    }
    if (recording?.running && recording.seconds_left <= STOP_AT_SECONDS) {
      await finish();
    } else {
      show(recording);
    }
  } catch {
    // The bridge may be restarting
    timer = setTimeout(poll, POLL_MS * 3);
  }
}

function finish() {
  return run("Asking the device how it is now...", "recording/stop", {});
}

start.addEventListener("click", () => {
  what.value = "";
  latest = null;
  run("Getting ready...", "recording/start", { device: devices.value });
});
stop.addEventListener("click", finish);
what.addEventListener("input", () => {
  if (latest && !latest.running) {
    share();
  }
});

copy.addEventListener("click", async () => {
  const text = find("recording");
  let copied = false;
  try {
    await navigator.clipboard.writeText(text.textContent);
    copied = true;
  } catch {
    // A page that is not served over HTTPS has no clipboard of its own
    getSelection().selectAllChildren(text);
    copied = document.execCommand("copy");
  }
  copy.textContent = copied ? "Copied" : "Press Ctrl+C to copy";
  setTimeout(() => (copy.textContent = "Copy"), 3000);
});

async function load() {
  const all = await ask("devices");
  const recordable = all.filter((device) => device.recordable);
  if (!recordable.length) {
    unavailable(
      "This needs your Govee account's email and password in the settings of Govee2MQTT, and a device that reports over Wi-Fi.",
    );
    return;
  }
  for (const { id, name, sku } of recordable) {
    const option = document.createElement("option");
    option.value = id;
    option.textContent = `${name} (${sku})`;
    devices.append(option);
  }
  const chosen = new URLSearchParams(location.search).get("device");
  if (recordable.some((device) => device.id === chosen)) {
    devices.value = chosen;
  }
  find("steps").hidden = false;

  // One that was going on when the page was loaded again. An earlier one is
  // of no use here, as what was changed is not known any more.
  const recording = await ask("recording");
  show(recording?.running ? recording : null);
}

load().catch((error) => unavailable(`The devices could not be read: ${error.message}`));
