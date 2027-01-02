// Isolated Chrome profile and a private DevTools pipe. No network debugging port.
import {spawn} from "node:child_process";
import {readFileSync, writeFileSync} from "node:fs";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";
const {port,token,scope,other,home,source,revision,otherSource}=JSON.parse(readFileSync(0,"utf8"));
const chrome=spawn("/usr/bin/google-chrome",["--headless","--disable-background-networking","--no-first-run",
  "--disable-sync","--remote-debugging-pipe","--user-data-dir="+home+"/chrome","about:blank"],
  {env:{...process.env,PATH:"/usr/bin:/bin"},stdio:["ignore","ignore","ignore","pipe","pipe"]});
let id=0, buf="", sessionId;
const pending=new Map();
chrome.stdio[4].setEncoding("utf8").on("data",chunk=>{
  buf+=chunk;
  while (buf.includes("\0")) {
    const end=buf.indexOf("\0"), msg=JSON.parse(buf.slice(0,end));
    buf=buf.slice(end+1);
    if (pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  }
});
function send(method,params={}) {
  return new Promise((resolve,reject)=>{
    const timeout=setTimeout(()=>reject(new Error("Timeout "+method)),20000);
    pending.set(++id,msg=>{
      clearTimeout(timeout);
      if (msg.error) reject(new Error(method)); else resolve(msg.result);
    });
    chrome.stdio[3].write(JSON.stringify({id,method,params,sessionId})+"\0");
  });
}
async function evaluate(expression) {
  const result=await send("Runtime.evaluate",{expression,returnByValue:true});
  if (result.exceptionDetails) throw new Error("Page evaluation failed");
  return result.result.value;
}
async function waitFor(expression) {
  for (let i=0;i<80;i++) {
    if (await evaluate(expression)) return;
    await delay(80);
  }
  throw new Error("Dashboard state timed out: "+expression.split(".")[0]);
}
async function checkDecision() {
  const expected=JSON.parse(readFileSync(home+"/expected.json","utf8"));
  await waitFor("document.getElementById('nav-decisions')!==null");
  await evaluate("document.getElementById('turn').value="+JSON.stringify(expected.turn)+
    ";document.getElementById('turn').onchange();document.getElementById('nav-decisions').click()");
  assert.equal(await evaluate("document.getElementById('turn').value"),expected.turn);
  const rows="document.querySelectorAll('#content table')[1].tBodies[0].rows";
  assert.equal(await evaluate(rows+".length"),2);
  for (const [index,item] of expected.contributions.entries()) {
    const text=await evaluate(rows+"["+index+"].textContent");
    for (const field of ["recommendation","source","revision","presentation","change"]) {
      if (item[field]) assert(text.includes(item[field]));
    }
    assert(text.includes(item.influence==="applied" ? "Übernommen" : "Unbekannt"));
  }
  const grant=home+"/access.json";
  const access=JSON.parse(readFileSync(grant,"utf8"));
  access.references=access.references.filter(id=>id!==expected.decision);
  writeFileSync(grant,JSON.stringify(access));
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.getElementById('content').innerText.includes('Quelle nicht verfügbar')");
  for (const id of [expected.decision,...expected.contributions.map(c=>c.recommendation)]) {
    assert(!await evaluate("document.body.innerHTML.includes("+JSON.stringify(id)+")"));
    assert(!JSON.stringify(await send("Page.getNavigationHistory")).includes(id));
  }
}
async function checkDashboard() {
  const {targetId}=await send("Target.createTarget",{url:"about:blank"});
  ({sessionId}=await send("Target.attachToTarget",{targetId,flatten:true}));
  await send("Emulation.setDeviceMetricsOverride",{width:360,height:720,deviceScaleFactor:1,mobile:false});
  await send("Page.navigate",{url:"http://127.0.0.1:"+port+"/"});
  await waitFor("document.readyState==='complete' && document.getElementById('key')");
  await evaluate("document.getElementById('key').value="+JSON.stringify(token)+";document.querySelector('form').requestSubmit()");
  if (process.argv.includes("--decision")) return checkDecision();
  if (process.argv.includes("--impact")) {
    const {checkImpact}=await import("./dashboard_impact.mjs");
    return checkImpact({home,evaluate,waitFor,send});
  }
  await waitFor("document.querySelector('#nav-memory')!==null");
  assert(await evaluate("document.body.innerText.includes('Kein Treffer bestätigt')"));
  const last=await evaluate("document.getElementById('time').textContent");
  assert(last.startsWith("Letzter Abruf"));
  await send("Network.enable");
  const network=offline=>send("Network.emulateNetworkConditions",{
    offline,latency:0,downloadThroughput:-1,uploadThroughput:-1
  });
  await network(true);
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.getElementById('status').textContent.includes('Verbindung unterbrochen')");
  assert.equal(await evaluate("document.getElementById('time').textContent"),last);
  assert.equal(await evaluate("document.getElementById('content').textContent"),"");
  assert.equal(await evaluate("document.getElementById('turn').options.length"),0);
  await network(false);
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.getElementById('status').textContent==='Wieder verbunden'");
  assert(await evaluate("document.body.innerText.includes('Kein Treffer bestätigt')"));
  if (process.env.CG_TEST_SCREENSHOT) {
    await send("Emulation.setDeviceMetricsOverride",{width:1360,height:840,deviceScaleFactor:1,mobile:false});
    const {data}=await send("Page.captureScreenshot",{format:"png"});
    writeFileSync(process.env.CG_TEST_SCREENSHOT,Buffer.from(data,"base64"),{flag:"wx",mode:0o600});
    await send("Emulation.setDeviceMetricsOverride",{width:360,height:720,deviceScaleFactor:1,mobile:false});
  }
  await evaluate("document.getElementById('nav-memory').focus()");
  for (const type of ["keyDown","keyUp"]) await send("Input.dispatchKeyEvent",{
    type,key:"Enter",code:"Enter",text:type==="keyDown"?"\r":"",windowsVirtualKeyCode:13
  });
  await waitFor("document.querySelector('#filter-kind')!==null");
  assert.equal(await evaluate("document.querySelectorAll('tbody tr').length"),10);
  assert(await evaluate("document.documentElement.scrollWidth<=360"));
  assert(await evaluate("document.getElementById('content').textContent.includes("+JSON.stringify(source)+")"));
  const contains = value => evaluate("document.body.innerHTML.includes("+JSON.stringify(value)+")");
  assert(!await contains(otherSource));
  assert(!await contains("/private/hidden"));
  assert(await contains("Git-Hinweis") && await contains("Veraltet"));
  const filterKind = kind => evaluate("document.querySelector('#filter-kind').value="+
    JSON.stringify(kind)+";document.querySelector('#filter-kind').onchange()");
  await filterKind("test_execution");
  assert.equal(await evaluate("document.querySelectorAll('tbody tr').length"),1);
  const fact=await evaluate("document.querySelector('tbody').innerText");
  assert(fact.includes("Testausführung") && fact.includes("Unvollständig") && fact.includes("Prüfung"));
  await evaluate("document.querySelectorAll('tbody details').forEach(d=>d.open=true)");
  for (const id of [source,revision]) {
    assert(await evaluate("document.body.innerText.includes("+JSON.stringify(id)+")"));
  }
  await filterKind("");
  await evaluate("document.querySelector('#pages button:last-child').click()");
  assert(await evaluate("document.getElementById('pages').textContent.includes('2 / 3')"));
  for (const page of ["lessons","decisions","impact"]) {
    await evaluate("document.getElementById('nav-"+page+"').click()");
    assert(await evaluate("document.getElementById('content').textContent.length>0"));
    if (page==="lessons") {
      assert.equal(await evaluate("document.querySelectorAll('tbody tr').length"),1);
      const lesson=await evaluate("document.getElementById('content').innerText");
      for (const word of ["Ergebnisbeleg","Prüfbeleg","Zulässig","Wiederhergestellt","keine Anwendung"]) {
        assert(lesson.includes(word));
      }
    }
  }
  assert(await evaluate("document.body.innerText.includes('-10') && document.body.innerText.includes('13')"));
  await evaluate("document.getElementById('nav-memory').click()");
  await evaluate("document.querySelectorAll('tbody details').forEach(d=>d.open=true)");
  const grant=home+"/access.json";
  const access=JSON.parse(readFileSync(grant));
  access.references=access.references.filter(id=>id!==source);
  writeFileSync(grant,JSON.stringify(access));
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.getElementById('content').innerText.includes('Keine freigegebenen Einträge')");
  assert(!await contains(source));
  assert.equal(await evaluate("document.getElementById('pages').textContent"),"");
  access.references.push(source);
  writeFileSync(grant,JSON.stringify(access));
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.querySelectorAll('tbody tr').length===10");
  assert(await contains(source));
  const change="document.getElementById('scope').value="+JSON.stringify(other)+";document.getElementById('scope').onchange()";
  assert.equal(await evaluate(change+";document.getElementById('content').textContent"),"");
  await waitFor("document.querySelector('tbody')!==null");
  assert.equal(await evaluate("document.querySelectorAll('tbody tr').length"),1);
  assert(await contains(otherSource));
  assert(!await contains(source) && !await contains(revision));
  for (const id of [source,revision,scope]) {
    assert(!await evaluate("document.getElementById('content').innerHTML.includes("+JSON.stringify(id)+")"));
    assert(!JSON.stringify(await send("Page.getNavigationHistory")).includes(id));
  }
  const file=home+"/other/access.json";
  writeFileSync(file,JSON.stringify({...JSON.parse(readFileSync(file)),expires:0}));
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("!document.getElementById('login').hidden");
  assert.equal(await evaluate("document.getElementById('content').textContent"),"");
  assert.equal(await evaluate("document.getElementById('scope').options.length"),0);
  assert(!await contains(otherSource));
  assert.equal(await evaluate("localStorage.length+sessionStorage.length"),0);
  console.log("Chrome: keyboard, 360 px, pagination, five views, switch and revocation passed");
}
try {
  await checkDashboard();
} finally {
  chrome.kill();
  if (chrome.exitCode===null) await Promise.race([new Promise(done=>chrome.once("exit",done)),delay(1500)]);
}
