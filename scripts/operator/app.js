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
let active, expiry, retry, revision, previousPath, nextRead = 0;
const periods = new Map([["1h",3600],["24h",86400],["7d",604800]]);
const decisions = new Map([["allowed","Erlaubt"],["denied","Abgelehnt"]]);
const operations = new Map([["observation","Beobachtung"],["effect","Änderung"]]);
const stages = new Map([["authorize","Autorisierung"],["pre_effect","Prüfung vor Ausführung"]]);

function syncView() {
  const activity = element("view").value === "activity";
  element("filters").disabled = !activity;
  element("filters").hidden = !activity;
  element("target-type").textContent = activity ? "Sitzung" : "Konnektor";
}

function announce(message, error=false) {
  element("status").toggleAttribute("data-error", error);
  element("status").textContent = message;
}

function reset(clearTarget) {
  active?.abort();
  active = undefined;
  clearTimeout(expiry);
  revision = undefined;
  previousPath = undefined;
  if (report.contains(document.activeElement)) element("scope").focus();
  report.hidden = true;
  delete report.dataset.state;
  for (const id of ["heading","reason","area","name","revision","observed","expires","source","retention"]) {
    element(id).textContent = "";
  }
  if (clearTarget) target.reset();
  syncView();
  element("activity").hidden = true;
  element("journal").replaceChildren();
  element("limits").hidden = true;
  element("settings").replaceChildren();
  read.textContent = "Abrufen";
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

const fields = [
  ["inbound_frame_bytes", "Eingehender Frame", 16777216, "Byte"],
  ["outbound_frame_bytes", "Ausgehender Frame", 16777216, "Byte"],
  ["message_bytes", "Nachricht", 16777216, "Byte"],
  ["inventory_bytes", "Inventar", 67108864, "Byte"],
  ["items", "Einträge", 65536, ""],
  ["pages", "Seiten", 1024, ""],
  ["events_per_request", "Ereignisse pro Anfrage", 4096, ""],
  ["call_timeout_ns", "Zeitlimit für Aufrufe", 3600000000000, "ns"],
  ["shutdown_ns", "Zeitlimit zum Beenden", 5000000000, "ns"]
];

function validLimits(values) {
  return values && Object.keys(values).length === fields.length
    && fields.every(([key,,max]) => Number.isSafeInteger(values[key])
      && values[key] > 0 && values[key] <= max)
    && values.inbound_frame_bytes <= values.message_bytes
    && values.outbound_frame_bytes <= values.message_bytes;
}

function renderLimits(values) {
  const rows = element("settings");
  for (const [key,label,,unit] of fields) {
    const row = rows.insertRow();
    const heading = document.createElement("th");
    heading.scope = "row";
    heading.textContent = label;
    row.append(heading);
    row.insertCell().textContent = (values[key].toLocaleString("de-DE")+" "+unit).trim();
  }
  element("limits").hidden = false;
}

function validRevision(value) {
  return typeof value === "string" && /^(0|[1-9]\d{0,19})$/.test(value)
    && BigInt(value) <= 18446744073709551615n;
}

function validActivity(sample, query) {
  const start = (sample.observed_at - periods.get(query.period)) * 1000;
  return sample.source === "session_policy_audit" && Object.keys(sample).length === 6
    && typeof sample.partial === "boolean" && Array.isArray(sample.events)
    && sample.events.length <= 50 && (!sample.partial || sample.events.length === 50)
    && sample.events.every(row => row && Object.keys(row).length === 5
      && Number.isSafeInteger(row.recorded_at_ms) && row.recorded_at_ms >= Math.max(0,start)
      && row.recorded_at_ms < (sample.observed_at + 1) * 1000
      && validRevision(row.revision) && BigInt(row.revision) <= BigInt(sample.revision)
      && operations.has(row.operation) && stages.has(row.stage) && decisions.has(row.decision)
      && (query.decision === "all" || query.decision === row.decision));
}

function valid(sample, query) {
  const current = validRevision(sample?.revision)
    && Number.isSafeInteger(sample.observed_at) && sample.observed_at >= 0
    && sample.expires_at === sample.observed_at + 15
    && sample.observed_at * 1000 <= Date.now();
  if (!current) return false;
  if (query.view === "activity") return validActivity(sample, query);
  return sample.source === "mcp_host" && (query.view === "limits"
      ? Object.keys(sample).length === 5 && validLimits(sample.limits)
      : Object.keys(sample).length === 6 && states.has(sample.state)
        && sample.partial === (sample.state === "unknown"));
}

function renderActivity(sample) {
  element("retention").textContent = sample.partial
    ? "Nur die letzten 50 Treffer sind sichtbar. Grenzen Sie den Zeitraum oder die Entscheidung ein."
    : "Gespeicherte Einträge in Journalreihenfolge, neueste zuerst.";
  for (const row of sample.events) {
    const item = document.createElement("li");
    item.dataset.decision = row.decision;
    const title = document.createElement("strong");
    title.textContent = [decisions.get(row.decision), operations.get(row.operation)].join(" · ");
    const details = document.createElement("span");
    details.textContent = [stages.get(row.stage),date.format(row.recorded_at_ms),"Revision "+row.revision].join(" · ");
    item.append(title,details);
    element("journal").append(item);
  }
  element("activity").hidden = false;
  return [sample.events.length ? "Richtlinienentscheidungen" : "Keine gespeicherten Treffer",
    "Die Ansicht enthält nur gespeicherte Konnektorentscheidungen der eigenen Sitzung. Löschung und Aufbewahrungsfristen können Lücken verursachen. Ob die Aktion ausgeführt wurde, bleibt offen."];
}

function renderDetails(sample) {
  if (sample.events) return renderActivity(sample);
  if (!sample.limits) return states.get(sample.state);
  renderLimits(sample.limits);
  return ["Konfiguration des Konnektors", "Für Frames gilt jeweils der kleinere Wert aus Richtungs- und Nachrichtenlimit. Die Werte stammen aus der aktiven Hostkonfiguration."];
}

function show(sample, query) {
  const remaining = sample.expires_at * 1000 - Date.now();
  if (remaining <= 0) {
    reset(true);
    announce(stale, true);
    return;
  }
  revision = sample.revision;
  previousPath = query.path;
  const [title, reason] = renderDetails(sample);
  report.dataset.state = sample.state ?? query.view;
  element("source").textContent = sample.events ? "Sitzungsjournal" : "Lokaler MCP-Host";
  element("object-type").textContent = sample.events ? "Sitzung" : "Konnektor";
  element("heading").textContent = title;
  element("reason").textContent = reason;
  element("area").textContent = query.scope;
  element("name").textContent = query.id;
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
  if (event.target === element("view") || event.target === element("scope")) element("connector").value = "";
  reset(false);
  announce("Ziel geändert. Bitte erneut abrufen.");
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

function selectedQuery() {
  const scope = element("scope").value, id = element("connector").value;
  const view = element("view").value;
  if (!segment(scope)) return null;
  const base = "/operator/v1/scopes/"+scope;
  if (view === "activity") {
    const period = element("period").value, decision = element("decision").value;
    if (!/^[a-zA-Z0-9][a-zA-Z0-9._:-]{0,127}$/.test(id) || !periods.has(period)
        || (decision !== "all" && !decisions.has(decision))) return null;
    return {view,scope,id,period,decision,path:base+"/sessions/"+id+"/activity/"+period+"/"+decision};
  }
  if (!segment(id) || !["health","limits"].includes(view)) return null;
  return {view,scope,id,path:base+"/connectors/"+id+"/"+view};
}

target.onsubmit = async event => {
  event.preventDefault();
  if (active || performance.now() < nextRead) return;
  const query = selectedQuery();
  const headers = {"X-CG-Operator":"1"};
  if (revision !== undefined && query?.path === previousPath) headers["X-CG-Expected-Revision"] = revision;
  reset(false);
  if (!query) {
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
    const response = await fetch(query.path, {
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
    if (!valid(sample, query) || controller.signal.aborted
        || (headers["X-CG-Expected-Revision"] ?? sample.revision) !== sample.revision) throw new Error("Invalid health observation");
    show(sample, query);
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
