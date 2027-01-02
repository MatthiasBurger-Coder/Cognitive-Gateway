"use strict";
const element = id => document.getElementById(id);
const target = element("target"), report = element("report"), read = element("read");
const states = new Map([
  ["healthy", ["✓ Betriebsbereit", "Der Host meldet einen erfolgreichen Aufruf und aktuell keine Einschränkung."]],
  ["degraded", ["△ Eingeschränkt", "Der Host meldet eine Einschränkung. Die Ursache ist nicht verfügbar."]],
  ["unavailable", ["× Nicht verfügbar", "Der Host meldet diesen Konnektor als nicht verfügbar."]],
  ["unknown", ["? Unbekannt", "Teilweise erfasst. Es liegt kein bestätigter erfolgreicher Aufruf vor."]]
]);
const errors = new Map([
  [400, "Ungültige Anfrage. Bitte beide Kennungen prüfen."],
  [401, "Sitzung fehlt oder ist abgelaufen. Bitte die Sitzung beim Betreiber erneuern."],
  [403, "Zugriff verweigert."],
  [409, "Revision geändert. Bitte das Ziel erneut auswählen."],
  [503, "Quelle nicht verfügbar. Der Zustand ist unbekannt."]
]);
const stale = "Beobachtung veraltet. Bitte erneut abrufen.";
const date = new Intl.DateTimeFormat("de-DE", {
  dateStyle:"medium", timeStyle:"long", timeZone:"UTC"
});
let active, expiry, retry, revision, nextRead = 0;

function announce(message, error=false) {
  element("status").toggleAttribute("data-error", error);
  element("status").textContent = message;
}

function reset(clearTarget) {
  active?.abort();
  active = undefined;
  clearTimeout(expiry);
  revision = undefined;
  if (report.contains(document.activeElement)) element("scope").focus();
  report.hidden = true;
  delete report.dataset.state;
  for (const id of ["heading","reason","area","name","revision","observed","expires"]) {
    element(id).textContent = "";
  }
  if (clearTarget) target.reset();
  read.textContent = "Status abrufen";
  element("clear").textContent = "Leeren";
  updateButton();
}

function updateButton() {
  clearTimeout(retry);
  const wait = nextRead - performance.now();
  read.setAttribute("aria-disabled", String(Boolean(active) || wait > 0));
  if (wait > 0) retry = setTimeout(updateButton, Math.ceil(wait));
}

function segment(id) {
  return /^[a-zA-Z0-9._-]{1,128}$/.test(id) && id !== "." && id !== "..";
}

function valid(sample) {
  return sample?.source === "mcp_host" && Object.keys(sample).length === 6
    && typeof sample.revision === "string" && /^(0|[1-9]\d{0,19})$/.test(sample.revision)
    && BigInt(sample.revision) <= 18446744073709551615n
    && Number.isSafeInteger(sample.observed_at) && sample.observed_at >= 0
    && sample.expires_at === sample.observed_at + 15
    && sample.observed_at * 1000 <= Date.now()
    && states.has(sample.state) && sample.partial === (sample.state === "unknown");
}

function show(sample, scope, connector) {
  const remaining = sample.expires_at * 1000 - Date.now();
  if (remaining <= 0) {
    reset(true);
    announce(stale, true);
    return;
  }
  revision = sample.revision;
  const [title, reason] = states.get(sample.state);
  report.dataset.state = sample.state;
  element("heading").textContent = title;
  element("reason").textContent = reason;
  element("area").textContent = scope;
  element("name").textContent = connector;
  element("revision").textContent = revision;
  element("observed").textContent = date.format(sample.observed_at * 1000);
  element("expires").textContent = date.format(sample.expires_at * 1000);
  report.hidden = false;
  read.textContent = "Aktualisieren";
  announce("Zugriff bestätigt. " + title);
  expiry = setTimeout(() => {
    reset(true);
    announce(stale, true);
  }, remaining);
}

target.addEventListener("input", event => {
  if (event.target === element("scope") && (!report.hidden || active)) element("connector").value = "";
  reset(false);
  announce("Ziel geändert. Bitte Status abrufen.");
});
element("clear").onclick = () => {
  reset(true);
  announce("Auswahl geleert.");
  element("scope").focus();
};
window.addEventListener("pagehide", () => {
  reset(true);
  announce("Noch keine Beobachtung abgerufen.");
});
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    reset(true);
    announce("Ansicht geleert. Bitte Ziel erneut auswählen.");
  }
});

target.onsubmit = async event => {
  event.preventDefault();
  if (active || performance.now() < nextRead) return;
  const scope = element("scope").value, connector = element("connector").value;
  const headers = {"X-CG-Operator":"1"};
  if (revision !== undefined && scope === element("area").textContent
      && connector === element("name").textContent) headers["X-CG-Expected-Revision"] = revision;
  reset(false);
  if (!segment(scope) || !segment(connector)) {
    announce(errors.get(400), true);
    return;
  }
  const controller = new AbortController();
  active = controller;
  nextRead = performance.now() + 1000;
  const deadline = setTimeout(() => controller.abort(), 4000);
  updateButton();
  element("clear").textContent = "Abbrechen";
  announce("Status wird abgerufen …");
  try {
    const response = await fetch("/operator/v1/scopes/"+scope+"/connectors/"+connector+"/health", {
      headers, signal:controller.signal, mode:"same-origin", credentials:"same-origin",
      cache:"no-store", redirect:"error", referrerPolicy:"no-referrer"
    });
    if (active !== controller) return;
    if (response.status !== 200) {
      reset(true);
      announce(errors.get(response.status) ?? "Abfrage fehlgeschlagen.", true);
      return;
    }
    if (response.headers.get("Content-Type") !== "application/json"
        || response.headers.get("Cache-Control") !== "no-store") throw new Error("Unexpected response headers");
    const sample = await response.json();
    if (active !== controller) return;
    if (!valid(sample) || controller.signal.aborted
        || (headers["X-CG-Expected-Revision"] ?? sample.revision) !== sample.revision) throw new Error("Invalid health observation");
    show(sample, scope, connector);
  } catch {
    if (active === controller) {
      reset(true);
      announce("Kein gültiger Status verfügbar. Bitte erneut versuchen.", true);
    }
  } finally {
    clearTimeout(deadline);
    if (active === controller) {
      active = undefined;
      element("clear").textContent = "Leeren";
      updateButton();
    }
  }
};
if (location.protocol === "https:" && location.hostname === "127.0.0.1" && window.top === window) {
  read.disabled = false;
} else {
  target.onsubmit = event => event.preventDefault();
  announce("Nur über den lokalen HTTPS-Dienst verfügbar.", true);
}
