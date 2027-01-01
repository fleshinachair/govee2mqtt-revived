import { LitElement, html, nothing } from "lit";

// The device list says with every refresh which version the bridge is. The
// first one is that of this page: the files it runs came from that bridge.
const EVENT = 'gv-bridge-version';
let page_version;

// Tells this module what the bridge is now, from the device list
export function report_version(version) {
  if (!version) {
    return;
  }
  page_version ??= version;
  window.dispatchEvent(new CustomEvent(EVENT, { detail: version }));
}

const COUNTDOWN_SECONDS = 60;
// After a touch or a key, this long counts as still busy
const BUSY_MS = 5000;
// A list or a colour picker stays open after the click that opened it
const OPENS = 'select, input[type=color]';

// The version in the header, so that a screenshot shows it. It is the page's
// own, not that of a bridge that was updated since.
class Version extends LitElement {
  _changed = () => this.requestUpdate();

  createRenderRoot() {
    return this;
  }

  connectedCallback() {
    super.connectedCallback();
    window.addEventListener(EVENT, this._changed);
  }

  disconnectedCallback() {
    super.disconnectedCallback();
    window.removeEventListener(EVENT, this._changed);
  }

  render() {
    return page_version ? html`<span class="small text-body-secondary">Version ${page_version}</span>` : nothing;
  }
}

// Says that the bridge was updated while this page was open, and loads the
// page again after a while. The countdown waits while somebody is using it.
class Updated extends LitElement {
  static properties = {
    _seconds: { state: true },
    _waiting: { state: true },
  };

  _timer;
  _busy_until = 0;
  _pressed = false;
  _opened = undefined;

  createRenderRoot() {
    return this;
  }

  connectedCallback() {
    super.connectedCallback();
    window.addEventListener(EVENT, this._heard);
    for (const type of ['pointerdown', 'pointerup', 'pointercancel', 'keydown', 'input', 'click', 'change', 'focusout']) {
      document.addEventListener(type, this._used, true);
    }
  }

  disconnectedCallback() {
    super.disconnectedCallback();
    clearInterval(this._timer);
    window.removeEventListener(EVENT, this._heard);
    for (const type of ['pointerdown', 'pointerup', 'pointercancel', 'keydown', 'input', 'click', 'change', 'focusout']) {
      document.removeEventListener(type, this._used, true);
    }
  }

  _heard = ({ detail }) => {
    if (detail === page_version) {
      // Put back to the version this page is from
      clearInterval(this._timer);
      this._timer = undefined;
      this._seconds = undefined;
    } else if (this._timer === undefined) {
      this._seconds = COUNTDOWN_SECONDS;
      this._timer = setInterval(this._tick, 1000);
    }
  };

  _used = (e) => {
    this._busy_until = Date.now() + BUSY_MS;
    if (e.type === 'pointerdown') {
      this._pressed = true;
    } else if (e.type === 'pointerup' || e.type === 'pointercancel') {
      this._pressed = false;
    } else if (e.type === 'click' && e.target.matches?.(OPENS)) {
      this._opened = e.target;
    } else if ((e.type === 'change' || e.type === 'focusout') && e.target === this._opened) {
      this._opened = undefined;
    }
  };

  _is_busy() {
    return this._pressed
      || Date.now() < this._busy_until
      // One that is gone from the page is not being used
      || Boolean(this._opened?.isConnected)
      // A verification code that was typed but not sent
      || Boolean(document.getElementById('gv-login-code')?.value);
  }

  _tick = () => {
    this._waiting = this._is_busy();
    if (this._waiting) {
      return;
    }
    this._seconds -= 1;
    if (this._seconds <= 0) {
      clearInterval(this._timer);
      this._reload();
    }
  };

  _reload = () => window.location.reload();

  render() {
    if (this._seconds === undefined) {
      return nothing;
    }
    return html`
      <div class="alert alert-info device-updated" role="status">
        <span>
          Govee2MQTT was updated.
          ${this._waiting
            ? 'This page refreshes once you are done.'
            : `This page refreshes in ${Math.max(this._seconds, 0)} seconds.`}
        </span>
        <button type="button" class="btn btn-sm btn-primary" @click=${this._reload}>Refresh now</button>
      </div>`;
  }
}

customElements.define("gv-version", Version);
customElements.define("gv-updated", Updated);
