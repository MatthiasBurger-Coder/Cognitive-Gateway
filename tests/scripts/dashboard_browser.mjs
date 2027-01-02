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
try {
  const {targetId}=await send("Target.createTarget",{url:"about:blank"});
  ({sessionId}=await send("Target.attachToTarget",{targetId,flatten:true}));
  await send("Emulation.setDeviceMetricsOverride",{width:360,height:720,deviceScaleFactor:1,mobile:false});
  await send("Page.navigate",{url:"http://127.0.0.1:"+port+"/"});
  await waitFor("document.readyState==='complete' && document.getElementById('key')");
  await evaluate("document.getElementById('key').value="+JSON.stringify(token)+";document.querySelector('form').requestSubmit()");
  await waitFor("document.querySelector('#nav-memory')!==null");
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
  const pick = (id,value) => evaluate("document.getElementById("+JSON.stringify(id)+").value="+
    JSON.stringify(value)+";document.getElementById("+JSON.stringify(id)+").onchange()");
  await pick("filter-kind","test_execution");
  assert.equal(await evaluate("document.querySelectorAll('tbody tr').length"),1);
  const fact=await evaluate("document.querySelector('tbody').innerText");
  assert(fact.includes("Testausführung") && fact.includes("Unvollständig") && fact.includes("Prüfung"));
  await evaluate("document.querySelectorAll('tbody details').forEach(d=>d.open=true)");
  for (const id of [source,revision]) {
    assert(await evaluate("document.body.innerText.includes("+JSON.stringify(id)+")"));
  }
  await pick("filter-kind","");
  const {memory}=JSON.parse(readFileSync(home+"/snapshot.json","utf8"));
  const [first,prior,sibling,current]=memory;
  const rows=()=>evaluate("Array.from(document.querySelectorAll('tbody tr'),r=>r.textContent)");
  await pick("filter-revision",prior.revision);
  const matching=await rows();
  assert.equal(matching.length,2);
  assert(matching.some(row=>row.includes(prior.id)) && matching.some(row=>row.includes(sibling.id)));
  await pick("turn",sibling.turn);
  assert.equal((await rows()).length,2);
  await pick("filter-revision",revision);
  const selected=await rows();
  assert.equal(selected.length,1);
  assert(selected[0].includes(current.id) && !selected[0].includes(first.id));
  await pick("turn","");
  await evaluate("document.querySelector('#pages button:last-child').click()");
  assert(await evaluate("document.getElementById('pages').textContent.includes('2 / 3')"));
  for (const page of ["lessons","decisions","impact"]) {
    await evaluate("document.getElementById('nav-"+page+"').click()");
    assert(await evaluate("document.getElementById('content').textContent.length>0"));
  }
  assert(await evaluate("document.body.innerText.includes('-10') && document.body.innerText.includes('13')"));
  await evaluate("document.getElementById('nav-memory').click()");
  await evaluate("document.querySelectorAll('tbody details').forEach(d=>d.open=true)");
  const grant=home+"/access.json";
  const access=JSON.parse(readFileSync(grant));
  await pick("turn",sibling.turn);
  await pick("filter-revision",prior.revision);
  assert.equal((await rows()).length,1);
  assert((await rows())[0].includes(sibling.id));
  await evaluate("document.querySelectorAll('tbody details').forEach(d=>d.open=true)");
  access.references=access.references.filter(id=>id!==prior.revision);
  writeFileSync(grant,JSON.stringify(access));
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.getElementById('filter-revision')?.options.length===2");
  assert(!await contains(prior.revision));
  assert(!await contains(sibling.id));
  assert(!JSON.stringify(await send("Page.getNavigationHistory")).includes(prior.revision));
  assert.equal((await rows()).length,1);
  assert((await rows())[0].includes(current.id));
  await pick("turn","");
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
} finally {
  chrome.kill();
  if (chrome.exitCode===null) await Promise.race([new Promise(done=>chrome.once("exit",done)),delay(1500)]);
}
