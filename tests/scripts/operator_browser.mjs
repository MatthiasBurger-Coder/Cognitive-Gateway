import {chromePipe} from "./chrome_pipe.mjs";
// Isolated Chrome profile and a private DevTools pipe. No network debugging port.
import {spawn} from "node:child_process";
import {readFileSync, mkdtempSync, rmSync} from "node:fs";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";
import {tmpdir} from "node:os";
const home=mkdtempSync(tmpdir()+"/cg-operator-");
const chrome=spawn("/usr/bin/google-chrome",["--headless","--disable-background-networking","--no-first-run",
  "--disable-sync","--remote-debugging-pipe","--user-data-dir="+home+"/chrome","about:blank"],
  {env:{...process.env,PATH:"/usr/bin:/bin"},stdio:["ignore","ignore","ignore","pipe","pipe"]});
let sessionId;
const {send,evaluate}=chromePipe(chrome,()=>sessionId,intercept);
async function waitFor(expression) {
  for (let i=0;i<80;i++) {
    if (await evaluate(expression)) return;
    await delay(80);
  }
  throw new Error("Operator state timed out: "+expression.split(".")[0]);
}
// Intercept every request before navigation. No listener or session issuer.
const origin="https://127.0.0.1:48237";
const assets=new Map([["/operator/",["index.html","text/html"]],
  ["/operator/app.js",["app.js","text/javascript"]],["/operator/style.css",["style.css","text/css"]]]);
const csp="default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; "+
          "base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const requests=[];
let reply="unknown", paused;
function activityResponse(pathname,respond) {
  const {kind,period,decision}=reply;
  assert.equal(pathname,"/operator/v1/scopes/team-a/sessions/fixture-1/activity/"+period+"/"+decision);
  if (kind==="revoked") return respond(403,"application/json","{}");
  const now=Math.floor(Date.now()/1000);
  const row={recorded_at_ms:now*1000-1,revision:"40",operation:"effect",stage:"pre_effect",decision:"denied"};
  const body={source:"session_policy_audit",revision:"42",observed_at:now,expires_at:now+15,
    partial:kind==="partial",events:[row]};
  if (kind==="partial") body.events=new Array(50).fill(row);
  if (kind==="over") body.events=new Array(51).fill(row);
  if (kind==="empty") body.events=[];
  if (kind==="payload") row.secret="PRIVATE_CANARY";
  if (kind==="wrong") row.decision="allowed";
  if (kind==="future") row.revision="43";
  if (kind==="past") row.recorded_at_ms=(now-3601)*1000;
  return respond(200,"application/json",JSON.stringify(body));
}
async function intercept({requestId,request}) {
  const {pathname,origin:host,search}=new URL(request.url);
  assert.equal(host,origin);
  assert.equal(search,"");
  assert.equal(request.method,"GET");
  const respond=(responseCode,type,body)=>send("Fetch.fulfillRequest",{
    requestId,responseCode,body:Buffer.from(body).toString("base64"),
    responseHeaders:[{name:"Content-Type",value:type},{name:"Cache-Control",value:"no-store"},
      {name:"Content-Security-Policy",value:csp}]
  });
  if (assets.has(pathname)) {
    const [file,type]=assets.get(pathname);
    return respond(200,type,readFileSync(new URL("../../scripts/operator/"+file,import.meta.url)));
  }
  if (pathname==="/favicon.ico") return respond(404,"text/plain","");
  const headers=new Headers(request.headers);
  assert.equal(headers.get("X-CG-Operator"),"1");
  requests.push(headers.get("X-CG-Expected-Revision"));
  if (typeof reply==="object") return activityResponse(pathname,respond);
  const view=["limits","oversized","extra","denyLimits"].includes(reply)?"limits":"health";
  assert.equal(pathname,"/operator/v1/scopes/team-a/connectors/fixture-1/"+view);
  if (reply==="denyLimits") return respond(403,"application/json","{}");
  if (reply==="offline") return send("Fetch.failRequest",{requestId,errorReason:"InternetDisconnected"});
  if (reply==="stall") { paused=requestId; return; }
  if (typeof reply==="number") return respond(reply,"application/json",JSON.stringify({code:"PRIVATE_CANARY"}));
  const age={stale:16,aging:13}[reply] ?? 0;
  const observed=Math.floor(Date.now()/1000)-age;
  const state=["stale","aging","invalid"].includes(reply)?"healthy":reply;
  const body={source:"mcp_host",revision:"18446744073709551615",observed_at:observed,
    expires_at:observed+15,state,partial:state==="unknown"};
  if (view==="limits") {
    delete body.state;
    delete body.partial;
    body.limits={inbound_frame_bytes:8192,outbound_frame_bytes:4096,message_bytes:8192,
      inventory_bytes:65536,items:1024,pages:8,events_per_request:64,
      call_timeout_ns:1000000000,shutdown_ns:5000000000};
    if (reply==="oversized") body.limits.inbound_frame_bytes=8193;
    if (reply==="extra") body.limits.secret="PRIVATE_CANARY";
  }
  if (reply==="invalid") body.payload="<img src=x>PRIVATE_CANARY";
  return respond(200,"application/json",JSON.stringify(body));
}
async function key(key,code) {
  for (const type of ["keyDown","keyUp"]) await send("Input.dispatchKeyEvent",{
    type,key,code:key,windowsVirtualKeyCode:code,
    text:type==="keyDown" && key==="Enter"?"\r":""
  });
}
async function submit(next) {
  reply=next;
  await waitFor('document.getElementById("read").getAttribute("aria-disabled")!=="true"');
  await evaluate(`document.getElementById("scope").value="team-a";
    document.getElementById("connector").value="fixture-1";
    document.querySelector("form").requestSubmit()`);
}
const status="document.getElementById('status').textContent";
async function cleared() {
  assert(await evaluate(`document.getElementById("report").hidden &&
    !document.body.textContent.includes("team-a") && !document.body.textContent.includes("fixture-1") &&
    !document.body.textContent.includes("18446744073709551615") &&
    !document.body.textContent.includes("PRIVATE_CANARY") &&
    [...document.querySelectorAll("input")].every(input=>input.value==="")`));
}
try {
  const {targetId}=await send("Target.createTarget",{url:"about:blank"});
  ({sessionId}=await send("Target.attachToTarget",{targetId,flatten:true}));
  await send("Page.bringToFront");
  await send("Fetch.enable",{patterns:[{urlPattern:"*"}]});
  await send("Page.navigate",{url:origin+"/operator/"});
  await waitFor("document.readyState==='complete' && document.getElementById('read')?.disabled===false");
  await cleared();
  await evaluate(`document.getElementById("scope").value="..";
    document.getElementById("connector").value="fixture-1";
    document.querySelector("form").requestSubmit()`);
  assert.equal(requests.length,0);
  assert(await evaluate(status+".includes('Ungültige')"));
  await evaluate("document.getElementById('clear').click()");
  await evaluate("document.getElementById('scope').focus()");
  await send("Input.insertText",{text:"team-a"});
  await key("Tab",9);
  await send("Input.insertText",{text:"fixture-1"});
  await key("Tab",9);
  assert(await evaluate("document.activeElement.id==='read' && getComputedStyle(document.activeElement).outlineStyle==='solid'"));
  await key("Enter",13);
  await waitFor("document.getElementById('report').dataset.state==='unknown'");
  assert.equal(await evaluate("document.activeElement.id"),"read");
  assert(await evaluate("document.body.innerText.includes('Teilweise erfasst')"));
  for (const [width,scale] of [[360,1],[768,1],[1360,1],[680,2]]) {
    await send("Emulation.setDeviceMetricsOverride",{width,height:800,deviceScaleFactor:scale,mobile:false});
    assert(await evaluate("document.documentElement.scrollWidth<=innerWidth"));
  }
  await send("Emulation.setDeviceMetricsOverride",{width:1360,height:800,deviceScaleFactor:1,mobile:false});
  await evaluate("document.body.style.zoom='200%'");
  assert(await evaluate("document.documentElement.scrollWidth<=innerWidth"));
  await evaluate("document.body.style.zoom='100%'");
  await key("Tab",9);
  await key("Tab",9);
  await key("Enter",13);
  await waitFor("document.activeElement.id==='heading'");
  await submit("degraded");
  await waitFor("document.getElementById('report').dataset.state==='degraded'");
  assert.deepEqual(requests,[null,"18446744073709551615"]);
  await submit(403);
  await waitFor(status+".includes('verweigert')");
  await cleared();
  for (const [response,expected] of [[401,"Sitzung"],[409,"Revision"],[503,"Quelle"],
      ["offline","Kein gültiger"],["invalid","Kein gültiger"],["stale","veraltet"]]) {
    await submit(response);
    await waitFor(status+".includes("+JSON.stringify(expected)+")");
    await cleared();
  }
  await submit("unavailable");
  await waitFor("document.getElementById('report').dataset.state==='unavailable'");
  const count=requests.length+1;
  await submit("stall");
  await waitFor(status+".includes('wird abgerufen')");
  await evaluate("document.querySelector('form').requestSubmit()");
  await delay(150);
  assert(paused);
  await evaluate(`const area=document.getElementById("scope");
    area.value="team-b";area.dispatchEvent(new Event("input",{bubbles:true}))`);
  assert(await evaluate("document.getElementById('report').hidden && document.getElementById('connector').value===''"));
  await send("Fetch.failRequest",{requestId:paused,errorReason:"Aborted"}).catch(()=>{});
  await delay(100);
  assert.equal(requests.length,count);
  assert(await evaluate(status+".includes('Ziel geändert')"));
  await submit("aging");
  await waitFor("document.getElementById('report').dataset.state==='healthy'");
  await waitFor(status+".includes('veraltet')");
  await cleared();
  await submit("stall");
  await waitFor(status+".includes('Kein gültiger')");
  await cleared();
  const chooseLimits = () => evaluate(`document.getElementById("view").value="limits";
    document.getElementById("view").dispatchEvent(new Event("input",{bubbles:true}))`);
  paused=undefined;
  await submit("stall");
  for (let n=0;n<40 && !paused;n++) await delay(25);
  assert(paused);
  await chooseLimits();
  await send("Fetch.failRequest",{requestId:paused,errorReason:"Aborted"}).catch(()=>{});
  await delay(100);
  assert(await evaluate(status+".includes('Ziel geändert')"));
  assert(await evaluate("document.getElementById('report').hidden"));
  for (const bad of ["denyLimits","oversized","extra"]) {
    await chooseLimits();
    await submit("limits");
    await waitFor("document.getElementById('report').dataset.state==='limits'");
    assert.equal(requests.at(-1),null);
    assert.equal(await evaluate("document.getElementById('settings').rows.length"),9);
    assert.equal(await evaluate("document.querySelectorAll('#limits thead th[scope=col]').length"),2);
    assert.equal(await evaluate("document.querySelectorAll('#settings th[scope=row]').length"),9);
    assert(await evaluate("document.getElementById('limits').innerText.includes('8.192 Byte')"));
    await submit(bad);
    await waitFor(status+".includes(" + JSON.stringify(bad==="denyLimits"?"verweigert":"Kein gültiger") + ")");
    assert.equal(requests.at(-1),"18446744073709551615");
    assert.equal(await evaluate("document.getElementById('settings').rows.length"),0);
    await cleared();
  }
  const select = (field,value) => evaluate(`{
    const control=document.getElementById(${JSON.stringify(field)});
    control.value=${JSON.stringify(value)};
    control.dispatchEvent(new Event("input",{bubbles:true}));
  }`);
  const rows="document.getElementById('journal').children.length";
  const shown="document.getElementById('report').dataset.state==='activity'";
  await select("view","activity");
  await submit({kind:"one",period:"1h",decision:"all"});
  await waitFor(shown);
  assert(await evaluate("document.getElementById('journal').innerText.includes('Abgelehnt')"));
  assert(await evaluate("document.getElementById('reason').innerText.includes('bleibt offen')"));
  await select("decision","denied");
  assert.equal(await evaluate(rows),0);
  await select("period","7d");
  await submit({kind:"partial",period:"7d",decision:"denied"});
  await waitFor(shown);
  assert.equal(requests.at(-1),null);
  assert.equal(await evaluate(rows),50);
  assert(await evaluate("document.getElementById('retention').innerText.includes('50')"));
  await submit({kind:"revoked",period:"7d",decision:"denied"});
  await waitFor(status+".includes('verweigert')");
  assert.equal(requests.at(-1),"42");
  await cleared();
  for (const kind of ["wrong","over","payload","future","past"]) {
    await select("view","activity");
    await select("decision","denied");
    await submit({kind,period:"1h",decision:"denied"});
    await waitFor(status+".includes('Kein gültiger')");
    assert.equal(await evaluate(rows),0);
    await cleared();
  }
  await select("view","activity");
  await submit({kind:"empty",period:"1h",decision:"all"});
  await waitFor(shown);
  assert(await evaluate("document.getElementById('heading').innerText.includes('Keine gespeicherten Treffer')"));
  await select("view","health");
  assert(await evaluate("document.getElementById('report').hidden && !document.getElementById('connector').value"));
  assert.equal(await evaluate("localStorage.length+sessionStorage.length"),0);
  console.log(JSON.stringify({fixture:"operator/v1",requests:requests.length,keyboard:true,expiry:true,denial:true}));
} finally {
  chrome.kill();
  if (chrome.exitCode===null) await Promise.race([new Promise(done=>chrome.once("exit",done)),delay(1500)]);
  if (chrome.exitCode!==null || chrome.signalCode!==null) {
    rmSync(home,{recursive:true,force:true,maxRetries:5,retryDelay:100});
  }
}
