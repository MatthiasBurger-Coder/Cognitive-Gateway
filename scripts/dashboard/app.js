"use strict";
const $ = id => document.getElementById(id);
const titles = {live:"Live-Monitor", memory:"Projektspeicher", lessons:"Lernzentrum",
                decisions:"Entscheidungen", impact:"Wirkung"};
const labels = {
  submitted:"Eingereicht", validated:"Aufgabe validiert", rejected:"Abgelehnt", unavailable:"Nicht verfügbar",
  no_match:"Kein Treffer bestätigt", timeout:"Zeitüberschreitung", denied:"Zugriff verweigert",
  unsupported:"Nicht unterstützt", clarification:"Rückfrage nötig", hit:"Treffer", presented:"Angezeigt",
  verification_suggested:"Prüfhinweis", verified:"Verifiziert", failed:"Fehlgeschlagen", reconnected:"Wieder verbunden",
  git_cochange:"Git-Hinweis", test_execution:"Testausführung", project:"Projekt", lesson:"Lektion",
  unknown:"Unbekannt", current:"Aktuell", stale:"Veraltet", partial:"Unvollständig", approved:"Freigegeben",
  pending:"Prüfung offen", retrieved:"Abgerufen", applied:"Übernommen", complete:"Erfasst",
  eligible:"Zulässig", ineligible:"Nicht zulässig",
  recovered:"Wiederhergestellt", interrupted:"Unterbrochen", revision:"Revision", task:"Aufgabe",
  history:"Verlauf", verification:"Prüfung", task_match:"Aufgabenbezug", revision_match:"Revisionsbezug",
  receipt:"Beleg", diagnostic:"Diagnose", pilot:"Pilot", hook:"Codex-Hook",
  capture_disabled:"Erfassung deaktiviert", writes_denied:"Schreibzugriff verweigert", idle:"Keine Erfassung",
  zero_eligible:"Keine geeignete Prüfung", acknowledgement_unconfirmed:"Bestätigung ausstehend",
  pending_review:"Prüfung offen", reviewed:"Geprüft", capture_expired:"Erfassung abgelaufen",
  capture_stalled:"Erfassung stockt", capture_failed:"Erfassung fehlgeschlagen", awaiting_capture:"Erfassung ausstehend",
  wrong_schema:"Unpassendes Schema", store_unavailable:"Speicher nicht verfügbar", disputed:"Strittig"
};
const label = v => labels[v] ?? v ?? "Unbekannt";
const date = t => t == null ? "Unbekannt" : new Date(t*1000).toLocaleString("de-DE");
const short = v => v.slice(0,12);
const num = n => n == null ? "Unbekannt" : n.toLocaleString("de-DE",{maximumFractionDigits:2});
const node = (tag, text) => {
  const el = document.createElement(tag);
  if (text != null) el.textContent = text;
  return el;
};
function button(text, fn) {
  const el = node("button",text);
  el.onclick = fn;
  return el;
}
function ref(id) {
  if (!id) return "Unbekannt";
  const detail = node("details");
  detail.append(node("summary",short(id)),node("code",id));
  return detail;
}
let bearer = "", data = null, view = "live", page = 0, filters = {}, epoch = 0, timer, expiry;
let disconnected = false;
const content = $("content");
function cards(items) {
  const row = node("div");
  row.className = "cards";
  for (const [name,value] of items) {
    const card = node("div");
    card.className = "card";
    card.append(node("small",name),node("strong",value));
    row.append(card);
  }
  content.append(row);
}
function table(columns, rows, title, paged=false) {
  content.append(node("h2", title));
  if (!rows.length) {
    content.append(node("p","Keine freigegebenen Einträge für diese Auswahl."));
    return;
  }
  if (paged && rows.length > 10) {
    const count = Math.ceil(rows.length/10);
    page = Math.min(page,count-1);
    const prev = button("Zurück",()=>{ page--; render(); });
    const next = button("Weiter",()=>{ page++; render(); });
    prev.disabled = page === 0;
    next.disabled = page+1 === count;
    $("pages").append(prev,node("span", (page+1)+" / "+count),next);
    rows = rows.slice(page*10,page*10+10);
  }
  const box = node("div"), grid = node("table");
  box.className = "scroll";
  box.tabIndex = 0;
  box.setAttribute("role","region");
  box.setAttribute("aria-label",title);
  const head = grid.createTHead().insertRow();
  for (const name of columns) {
    const th = node("th",name);
    th.scope = "col";
    head.append(th);
  }
  const body = grid.createTBody();
  for (const row of rows) {
    const tr = body.insertRow();
    for (const v of row) tr.insertCell().append(v);
  }
  box.append(grid);
  content.append(box);
}
function select(el, options, value) {
  el.replaceChildren(...options.map(([id,text])=>new Option(text,id)));
  if (options.some(([id])=>id===value)) el.value=value;
}
function filter(rows, fields) {
  for (const [key,title] of fields) {
    const values = [...new Set(rows.map(r=>r[key]))];
    const field = node("label",title), pick = node("select");
    pick.id="filter-"+key;
    select(pick,[["","Alle"],...values.map(v=>[v, v.length===64 ? short(v) : label(v)])],filters[key]);
    filters[key]=pick.value;
    pick.onchange=()=>{ filters[key]=pick.value; page=0; render(); $(pick.id).focus(); };
    field.append(pick);
    $("filters").append(field);
  }
  return rows.filter(r=>fields.every(([k])=>!filters[k] || filters[k]===r[k]));
}
function rate(r) {
  return [r.denominator ? num(100*r.rate)+" %" : "Unbekannt",
          r.numerator+" / "+r.denominator, num(r.unknown)];
}
function reportAge(report) {
  const seconds=Math.max(0,data.refreshed-report.at);
  if (seconds<60) return seconds+" s";
  if (seconds<3600) return Math.floor(seconds/60)+" min";
  return num(Math.floor(seconds/3600))+" h";
}
function analytics(report) {
  cards([["Aufgaben",report.population],["Fehlend",report.missing],["Ausgeschlossen",report.excluded],
         ["Vollständige Paare",report.pairs.length],["Ohne Vergleich",report.unmatched]]);
  const last=new Date(report.start+"T00:00:00Z");
  last.setUTCDate(last.getUTCDate()+report.days-1);
  const age=node("span",reportAge(report));
  age.id="report-age";
  const summary=node("p","Kohorte "+report.start+" bis "+last.toISOString().slice(0,10)+
                     " (UTC) · Bericht vom "+date(report.at)+" · Alter beim Abruf ");
  summary.append(age);
  content.append(summary);
  if (!report.groups.length) content.append(node("p",report.population
    ? "Keine auswertbaren Aufgaben in der Kohorte." : "Die Kohorte ist leer."));
  for (const g of report.groups) {
    const r=g.reviews;
    const group=g.client+" · Klasse "+short(g.task_class);
    table(["Messwert","Anteil","Anzahl / bekannt","Unbekannt"],[
      ["Erste Prüfung bestanden",...rate(g.first_pass)],["Belegte Änderung",...rate(g.reuse)],
      ["Rückfall in 7 Tagen",...rate(g.recurrence)],["Unabhängig geprüft",...rate(r.coverage)],
      ["Schädlich",...rate(r.harmful)],["Irreführend",...rate(r.misleading)],["Unnötig",...rate(r.unnecessary)]
    ],group+" · "+g.tasks+" Aufgaben");
    content.append(node("small","Eine Empfehlung kann in mehreren Kategorien zählen. "+
                        "Empfehlungen mit mehreren negativen Merkmalen: "+num(r.overlap)));
    table(["Messwert","Wert","Bekannt","Unbekannt / ungelöst"],[
      ["Weitere Versuche Ø",num(g.rework.mean),g.rework.known,g.rework.unknown],
      ["Reparatur in Minuten · Median",num(g.repair_minutes.median),g.repair_minutes.verified,g.repair_minutes.unresolved],
      ["Tokens ein / aus",num(g.tokens.input)+" / "+num(g.tokens.output),g.tokens.known,g.tokens.unknown]
    ],"Aufwand · "+group);
  }
  table(["Client","Δ Sekunden","Δ Tokens"],report.pairs.map(p=>[p.client,num(p.seconds),num(p.tokens)]),
        "Mit CG minus Kontrolllauf",true);
  content.append(node("p","Die Unterschiede sind beschreibend. Sie belegen keine ursächliche Einsparung."));
}
function render() {
  content.replaceChildren();
  $("pages").replaceChildren();
  $("filters").replaceChildren();
  $("heading").textContent=titles[view] ?? "Keine Ansicht freigegeben";
  if (!view) return;
  const rows=data[view], turn=$("turn").value;
  const selected=r=>!turn || r.turn===turn;
  const stamps={impact:"PROJEKT · KOHORTE",live:"BEOBACHTUNGEN"};
  $("stamp").textContent=stamps[view] ?? "STAND "+date(data.observed)+" · "+short(data.revision || "");
  if (view==="lessons" && (data.capture || data.unavailable.includes("capture"))) {
    cards([["Erfassung im Operatorprofil",label(data.capture?.status ?? "unavailable")],
           ["Letzter Fortschritt",date(data.capture?.at)]]);
  }
  if (!rows) {
    content.append(node("p","Quelle nicht verfügbar. Der Abruf lässt keinen Schluss auf Treffer zu."));
    return;
  }
  if (view==="live") {
    timeline(rows.filter(selected).reverse());
  } else if (view==="memory") {
    const shown=filter(rows.filter(selected),[["kind","Quelltyp"],["revision","Revision"]]);
    table(["Fakt","Typ","Quelle","Revision","Stand","Bezug","Beobachtet"],shown.map(r=>[
      ref(r.id),label(r.kind),ref(r.source),ref(r.revision),label(r.freshness),label(r.reason),date(r.at)
    ]),"Freigegebene Fakten",true);
  } else if (view==="lessons") {
    const shown=filter(rows.filter(selected),[["review","Prüfstatus"]]);
    table(["Lektion","Aufgabe A","Ergebnis","Ergebnisbeleg","Erfasst","Zustand","Prüfung","Prüfbeleg","Geprüft",
      "Gültigkeit","Aktuelle Zulässigkeit","Aufgabe B","Abgerufen","Quelle","Revision"],
      shown.map(r=>[ref(r.id),ref(r.origin),ref(r.outcome),ref(r.validation_ref),date(r.at),label(r.capture),
        label(r.review),ref(r.review_ref),date(r.reviewed),label(r.constraint),label(r.eligibility),
        ref(r.turn),date(r.recalled),ref(r.source),ref(r.revision)]),"Von der Erfassung zum Abruf",true);
    content.append(node("small","Ein Abruf allein belegt keine Anwendung."));
  } else if (view==="decisions") {
    if (!selected(rows)) { content.append(node("p","Keine Entscheidung für diese Aufgabe freigegeben.")); return; }
    cards([["Abruf",label(rows.lookup)],["Empfehlungen",rows.lookup==="hit"?rows.contributions.length:"Unbekannt"]]);
    table(["Entscheidung","Direkte Beobachtung","Aufgabe"],[[ref(rows.decision),ref(rows.direct),ref(rows.turn)]],"Unabhängige Beobachtung");
    table(["Empfehlung","Quelle","Revision","Stufe","Anzeige","Einfluss","Nachweis"],rows.contributions.map(c=>[
      ref(c.recommendation),ref(c.source),ref(c.revision),label(c.stage),ref(c.presentation),label(c.influence),ref(c.change)
    ]),"Beiträge des Gateways",true);
  } else analytics(rows);
}
function timeline(events) {
  const last=events[0];
  if (last) cards([["Letzter Schritt",label(last.stage)],["Aufgabe",short(last.turn)],
                   ["Beobachtet",date(last.at)],["Stand",data.refreshed-last.at>30?"Veraltet":"Aktuell"]]);
  const shown=filter(events,[["source","Quelle"],["stage","Schritt"]]);
  table(["Zeit","Schritt","Quelle","Aufgabe","Sitzung"],shown.map(r=>[
    date(r.at),label(r.stage),label(r.source),ref(r.turn),ref(r.session)]),"Letzte Ereignisse",true);
  content.append(node("small","Bis zu 512 Ereignisse · Abruf alle 5 s · nach 30 s veraltet"));
}
function reset(keepExpiry=false) {
  data=null;
  filters={};
  page=0;
  if (!keepExpiry) clearTimeout(expiry);
  for (const id of ["turn","nav","heading","stamp","filters","content","pages","time"]) $(id).replaceChildren();
}
function logout(message="") {
  ++epoch;
  disconnected=false;
  clearTimeout(timer);
  reset();
  bearer="";
  $("scope").replaceChildren();
  $("workspace").hidden=$("logout").hidden=true;
  $("login").hidden=false;
  $("status").textContent=message;
  $("key").focus();
}
function show(next) {
  const old=$("turn").value, active=document.activeElement.id;
  const turns=new Set();
  for (const r of [...(next.live||[]),...(next.memory||[]),...(next.lessons||[])]) turns.add(r.turn);
  if (next.decisions) turns.add(next.decisions.turn);
  select($("turn"),[["","Alle Aufgaben"],...[...turns].reverse().map(t=>[t,short(t)])],old);
  if (!next.views.includes(view)) view=next.views[0];
  data=next;
  $("nav").replaceChildren();
  for (const id of next.views) {
    const btn=button(titles[id],()=>{
      view=id; filters={}; page=0;
      show(data);
      $("nav-"+id).focus();
    });
    btn.id="nav-"+id;
    if (view===id) btn.setAttribute("aria-current","page");
    $("nav").append(btn);
  }
  render();
  if (active && $(active)) $(active).focus({preventScroll:true});
}
async function read(path) {
  const response=await fetch(path,{headers:{Authorization:"Bearer "+bearer},cache:"no-store",
                                  redirect:"error",signal:AbortSignal.timeout(4500)});
  if (response.status===403) throw new Error("denied");
  if (!response.ok) throw new Error("offline");
  return response.json();
}
async function refresh(change=false) {
  clearTimeout(timer);
  const run=++epoch;
  if (change) {
    reset();
    disconnected=false;
    $("status").textContent="";
  }
  try {
    const scopes=await read("/v1/scopes");
    if (run!==epoch) return;
    if (!scopes.length || ($("scope").value && !scopes.includes($("scope").value))) throw new Error("denied");
    select($("scope"),scopes.map(s=>[s,short(s)]),$("scope").value);
    const next=await read("/v1/snapshot/"+$("scope").value);
    if (run!==epoch) return;
    if (next.scope!==$("scope").value || next.expires*1000<=Date.now()) throw new Error("denied");
    $("login").hidden=true;
    $("workspace").hidden=$("logout").hidden=false;
    $("status").textContent=disconnected ? "Wieder verbunden" : "";
    disconnected=false;
    $("time").textContent="Letzter Abruf "+date(next.refreshed);
    const version=d=>JSON.stringify({...d,refreshed:0});
    if (!data || version(next)!==version(data) || (next.live||[]).some(e=>
         next.refreshed-e.at>30 && data.refreshed-e.at<=30)) show(next);
    else {
      data=next;
      if ($("report-age")) $("report-age").textContent=reportAge(next.impact);
    }
    clearTimeout(expiry);
    expiry=setTimeout(()=>logout("Freigabe abgelaufen."),Math.min(2147483647,next.expires*1000-Date.now()));
  } catch(e) {
    if (run!==epoch) return;
    if (e.message==="denied") return logout("Zugriff verweigert oder Freigabe abgelaufen.");
    const last=$("time").textContent;
    reset(true);
    disconnected=true;
    $("time").textContent=last;
    const problem=e.name==="TimeoutError" ? "Zeitüberschreitung" : "Verbindung unterbrochen";
    $("status").textContent=problem+". Neuer Versuch in 5 Sekunden.";
  }
  if (run===epoch) timer=setTimeout(()=>refresh(),5000);
}
$("login").onsubmit=e=>{
  e.preventDefault();
  bearer=$("key").value;
  $("key").value="";
  void refresh(true);
};
$("scope").onchange=()=>refresh(true);
$("turn").onchange=()=>{ filters={}; page=0; render(); };
$("refresh").onclick=()=>refresh();
$("logout").onclick=()=>logout();
window.addEventListener("pagehide",()=>logout());
