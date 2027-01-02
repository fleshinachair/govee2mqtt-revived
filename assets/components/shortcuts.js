import { LitElement, html, nothing } from "lit";

// The Tap-to-Run shortcuts of the Govee app, with a button for each. Shown only
// if there are any: they need a Govee account.

const RETRY_MS = 60000;
const DONE_MS = 3000;
const PREFIX = "One-Click: ";

export class Shortcuts extends LitElement {
  static properties = {
    _names: { state: true },
    // What became of the last press of each, by name
    _results: { state: true },
  };

  _timer;

  constructor() {
    super();
    this._names = [];
    this._results = {};
  }

  // In the normal DOM, for the Bootstrap styles
  createRenderRoot() {
    return this;
  }

  connectedCallback() {
    super.connectedCallback();
    this._load();
  }

  disconnectedCallback() {
    clearTimeout(this._timer);
    super.disconnectedCallback();
  }

  async _load() {
    try {
      const response = await fetch("../api/oneclicks");
      if (response.ok) {
        const shortcuts = await response.json();
        this._names = shortcuts
          .filter(({ entries, feasts }) => entries?.length || feasts?.length)
          .map(({ name }) => name);
        return;
      }
    } catch {
      // Tried again below
    }
    // There is no account, or the bridge is still signing in
    if (this.isConnected) {
      this._timer = setTimeout(() => this._load(), RETRY_MS);
    }
  }

  async _run(name) {
    const show = (result) => (this._results = { ...this._results, [name]: result });
    show({ busy: true });
    try {
      const response = await fetch("../api/oneclick/run", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name }),
      });
      if (!response.ok) {
        const answer = await response.json().catch(() => ({}));
        throw new Error(answer.msg ?? `status ${response.status}`);
      }
      const done = { done: true };
      show(done);
      setTimeout(() => this._results[name] === done && show(undefined), DONE_MS);
    } catch (error) {
      show({ error: error.message });
    }
  }

  render() {
    if (!this._names.length) {
      return nothing;
    }
    const errors = this._names.filter((name) => this._results[name]?.error);
    return html`
      <section class="mt-4" aria-labelledby="shortcuts">
        <h2 id="shortcuts" class="h5">Tap-to-Run</h2>
        <div class="d-flex flex-wrap gap-2">
          ${this._names.map((name) => {
            const { busy, done } = this._results[name] ?? {};
            return html`<button
              type="button"
              class="btn btn-sm ${done ? "btn-success" : "btn-outline-primary"}"
              ?disabled=${busy}
              @click=${() => this._run(name)}
            >${short(name)}${done ? " \u2713" : ""}</button>`;
          })}
        </div>
        ${errors.map((name) => html`<p class="alert alert-danger mt-2 mb-0" role="alert">
          ${short(name)} did not work: ${this._results[name].error}
        </p>`)}
      </section>`;
  }
}

const short = (name) => (name.startsWith(PREFIX) ? name.slice(PREFIX.length) : name);

customElements.define("gv-shortcuts", Shortcuts);
